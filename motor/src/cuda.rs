//! GPU NATIVA: a API do driver CUDA (o `nvcuda.dll` que vem com o driver NVIDIA, carregado em tempo de
//! execução pelo `cudarc`) + os kernels de `kernels/motor.cu`, compilados num fatbin que vai dentro do
//! executável. Nada de CUDA Toolkit, Docker ou WSL na máquina de destino.
//!
//! Dois usos:
//! - **forward residente** (Gemma 4, `arquiteturas/gemma4_cuda.rs`): a ativação não sai da placa; o token
//!   do decode é gravado num grafo CUDA; o prompt entra em lote (gemm);
//! - **linear a linear** (`Calculo`): LFM3, Qwen3.5 e o Gemma QAT com SRQ — cada linear sobe a entrada, roda
//!   gemv/gemm e baixa a saída.
//!
//! Pesos sobem UMA vez e ficam residentes, identificados pelo endereço na RAM + impressão digital (o
//! endereço sozinho reaproveitava peso velho quando outra matriz era alocada no mesmo lugar). Formatos na
//! placa: bf16, Q8 (blocos de 32 int8 + escala f16), Q6 (blocos de 24 bytes + escala f16) e f32. O cache KV do forward
//! residente tem formato próprio ([`KvPlaca`]).

use crate::comum::{Calculo, Formato, FormatoCache, Linear, srq};
use crate::formatos::{BLOCO, BYTES_Q6};
use anyhow::{Result, anyhow, bail};
use cudarc::driver::sys;
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

/// Os kernels compilados (`ferramentas/compilar-kernels.ps1`).
static FATBIN: &[u8] = include_bytes!("../kernels/motor.fatbin");

/// Endereço na placa.
pub type Ptr = sys::CUdeviceptr;

/// `p + n` valores f32.
pub fn mais(p: Ptr, n: usize) -> Ptr {
    p + (n * 4) as u64
}

/// Os testes ligam para simular a placa cheia: toda alocação nova falha.
pub static CHEIA: AtomicBool = AtomicBool::new(false);

fn ok(r: sys::CUresult, oque: &str) -> Result<()> {
    if r == sys::CUresult::CUDA_SUCCESS {
        return Ok(());
    }
    let mut msg: *const std::ffi::c_char = std::ptr::null();
    // SAFETY: o driver devolve uma string estática.
    let texto = unsafe {
        if sys::cuGetErrorString(r, &mut msg) == sys::CUresult::CUDA_SUCCESS && !msg.is_null() {
            std::ffi::CStr::from_ptr(msg).to_string_lossy().into_owned()
        } else {
            format!("{r:?}")
        }
    };
    Err(anyhow!("CUDA ({oque}): {texto}"))
}

/// O driver NVIDIA está instalado e inicia? (decidido uma vez)
fn iniciar() -> Result<()> {
    static R: OnceLock<std::result::Result<(), String>> = OnceLock::new();
    R.get_or_init(|| {
        // SAFETY: só procura a biblioteca; não chama nada dela.
        if !unsafe { sys::is_culib_present() } {
            return Err("driver NVIDIA não encontrado (nvcuda.dll)".into());
        }
        // SAFETY: cuInit é seguro de chamar várias vezes.
        ok(unsafe { sys::cuInit(0) }, "cuInit").map_err(|e| e.to_string())
    })
    .clone()
    .map_err(|e| anyhow!(e))
}

/// Versão mínima do CUDA que o driver precisa aceitar (`cuDriverGetVersion`: 13000 = 13.0): o `motor.fatbin` é
/// compilado pelo nvcc 13.x. Um driver mais velho não recusa o fatbin, ele quebra lá dentro (0xc0000005 no
/// `nvcuda64.dll`, visto no driver 572.97 com uma RTX 2070) e derruba o app, sem deixar registro.
const CUDA_MINIMO: i32 = 13000;
/// O primeiro driver NVIDIA para Windows com CUDA 13.0.
const DRIVER_MINIMO: &str = "580";

/// O driver aceita os kernels deste build? Conferido antes de abrir a placa.
fn conferir_driver() -> Result<()> {
    let mut v = 0;
    // SAFETY: só lê a versão do driver; `iniciar` já confirmou que a biblioteca existe.
    ok(unsafe { sys::cuDriverGetVersion(&mut v) }, "versão do driver")?;
    if v < CUDA_MINIMO {
        bail!(
            "o driver NVIDIA instalado suporta até o CUDA {}.{} e o motor precisa do CUDA {}.{}: atualize o driver da placa para a versão {DRIVER_MINIMO} ou mais nova (nvidia.com/drivers). Até lá, use o modelo na CPU",
            v / 1000,
            (v % 1000) / 10,
            CUDA_MINIMO / 1000,
            (CUDA_MINIMO % 1000) / 10
        );
    }
    Ok(())
}

/// Capacidade mínima: os kernels saem para sm_75 (Turing) em diante.
const CC_MINIMA: (i32, i32) = (7, 5);

/// As placas NVIDIA utilizáveis (vazio sem driver ou sem placa compatível). Nome, total e arquitetura são
/// lidos uma vez; a memória livre, a cada chamada (pelo NVML).
pub fn placas() -> Vec<crate::InfoPlaca> {
    static FIXAS: OnceLock<Vec<crate::InfoPlaca>> = OnceLock::new();
    let livres = nvml::memoria_livre();
    FIXAS
        .get_or_init(placas_fixas)
        .iter()
        .map(|p| crate::InfoPlaca { vram_livre: livres.get(p.indice as usize).copied().unwrap_or(0), ..p.clone() })
        .collect()
}

fn placas_fixas() -> Vec<crate::InfoPlaca> {
    if iniciar().is_err() {
        return Vec::new();
    }
    let mut n = 0;
    // SAFETY: chamadas de consulta do driver, com saídas locais.
    unsafe {
        if sys::cuDeviceGetCount(&mut n) != sys::CUresult::CUDA_SUCCESS {
            return Vec::new();
        }
    }
    (0..n)
        .filter_map(|i| {
            let mut dev = 0;
            let mut nome = [0 as std::ffi::c_char; 128];
            let mut total = 0usize;
            let (mut ma, mut mi) = (0, 0);
            // SAFETY: idem.
            unsafe {
                if sys::cuDeviceGet(&mut dev, i) != sys::CUresult::CUDA_SUCCESS {
                    return None;
                }
                sys::cuDeviceGetName(nome.as_mut_ptr(), nome.len() as i32, dev);
                sys::cuDeviceTotalMem_v2(&mut total, dev);
                sys::cuDeviceGetAttribute(&mut ma, sys::CUdevice_attribute::CU_DEVICE_ATTRIBUTE_COMPUTE_CAPABILITY_MAJOR, dev);
                sys::cuDeviceGetAttribute(&mut mi, sys::CUdevice_attribute::CU_DEVICE_ATTRIBUTE_COMPUTE_CAPABILITY_MINOR, dev);
            }
            if (ma, mi) < CC_MINIMA {
                return None;
            }
            // SAFETY: string terminada em zero escrita pelo driver.
            let nome = unsafe { std::ffi::CStr::from_ptr(nome.as_ptr()) }.to_string_lossy().into_owned();
            Some(crate::InfoPlaca {
                indice: i as u32,
                vram_livre: 0,
                nome,
                vram_total: total as u64,
                arquitetura: format!("sm_{ma}{mi}"),
            })
        })
        .collect()
}

/// Memória livre de cada placa pelo NVML (vem com o driver), sem criar contexto CUDA — o contexto ocupa
/// ~300 MB da placa e só deve existir quando um modelo vai para lá. A ordem do NVML é a do barramento PCI;
/// o processo liga `CUDA_DEVICE_ORDER=PCI_BUS_ID` para a do CUDA ser a mesma.
mod nvml {
    use std::ffi::c_void;

    #[repr(C)]
    #[derive(Default)]
    struct Memoria {
        total: u64,
        livre: u64,
        usada: u64,
    }

    type FnMem = unsafe extern "C" fn(*mut c_void, *mut Memoria) -> i32;

    /// A biblioteca e as funções, carregadas uma vez.
    struct Nvml {
        _lib: libloading::Library,
        alcas: Vec<*mut c_void>,
        mem: FnMem,
    }

    // SAFETY: as alças do NVML valem para o processo todo; o NVML é seguro entre threads.
    unsafe impl Send for Nvml {}
    unsafe impl Sync for Nvml {}

    fn abrir() -> Option<Nvml> {
        // SAFETY: funções do NVML com as assinaturas da documentação; saídas locais.
        unsafe {
            let lib = libloading::Library::new("nvml.dll").ok()?;
            let ini = *lib.get::<unsafe extern "C" fn() -> i32>(b"nvmlInit_v2\0").ok()?;
            let conta = *lib.get::<unsafe extern "C" fn(*mut u32) -> i32>(b"nvmlDeviceGetCount_v2\0").ok()?;
            let pega = *lib.get::<unsafe extern "C" fn(u32, *mut *mut c_void) -> i32>(b"nvmlDeviceGetHandleByIndex_v2\0").ok()?;
            let mem = *lib.get::<FnMem>(b"nvmlDeviceGetMemoryInfo\0").ok()?;
            if ini() != 0 {
                return None;
            }
            let mut n = 0u32;
            if conta(&mut n) != 0 {
                return None;
            }
            let alcas = (0..n)
                .map(|i| {
                    let mut h = std::ptr::null_mut();
                    let _ = pega(i, &mut h);
                    h
                })
                .collect();
            Some(Nvml { _lib: lib, alcas, mem })
        }
    }

    pub fn memoria_livre() -> Vec<u64> {
        static N: std::sync::OnceLock<Option<Nvml>> = std::sync::OnceLock::new();
        let Some(n) = N.get_or_init(abrir) else { return Vec::new() };
        n.alcas
            .iter()
            .map(|&h| {
                let mut m = Memoria::default();
                // SAFETY: alça obtida do próprio NVML.
                if !h.is_null() && unsafe { (n.mem)(h, &mut m) } == 0 { m.livre } else { 0 }
            })
            .collect()
    }
}

// ─── memória ─────────────────────────────────────────────────────────────────────────────────────

/// O contexto primário de uma placa, segurado por quem precisa dele vivo: o `Gpu`, cada `Buf` e cada
/// `Grafo`. Só é solto quando o ÚLTIMO deles sai — um KV de sessão que sobrevive ao modelo não pode
/// encontrar o contexto já destruído ao se liberar.
struct Ctx {
    dev: sys::CUdevice,
    ctx: sys::CUcontext,
}

// SAFETY: identificadores do driver; o driver sincroniza o uso por dentro.
unsafe impl Send for Ctx {}
unsafe impl Sync for Ctx {}

impl Ctx {
    /// Roda `f` com este contexto empilhado na thread (qualquer thread).
    fn com<R>(&self, f: impl FnOnce() -> R) -> Option<R> {
        // SAFETY: contexto vivo enquanto `self` existe; empilha e desempilha.
        unsafe {
            if sys::cuCtxPushCurrent_v2(self.ctx) != sys::CUresult::CUDA_SUCCESS {
                return None;
            }
            let r = f();
            let mut c = std::ptr::null_mut();
            sys::cuCtxPopCurrent_v2(&mut c);
            Some(r)
        }
    }
}

impl Drop for Ctx {
    fn drop(&mut self) {
        // SAFETY: retido em `Gpu::novo`; solto uma vez, quando ninguém mais o usa.
        unsafe {
            sys::cuDevicePrimaryCtxRelease_v2(self.dev);
        }
    }
}

/// Um buffer na placa (zerado), liberado ao sair — de qualquer thread (empilha o contexto para liberar).
pub struct Buf {
    pub p: Ptr,
    pub bytes: usize,
    ctx: Arc<Ctx>,
}

// SAFETY: ponteiro da placa + contexto do driver; o driver serializa o acesso.
unsafe impl Send for Buf {}
unsafe impl Sync for Buf {}

impl Buf {
    /// Zerado NA FILA da placa: a fila é `NON_BLOCKING` e não espera a fila padrão do driver — um
    /// `cuMemsetD8` comum podia zerar o buffer depois dos dados que subiram nele.
    fn bytes(ctx: &Arc<Ctx>, fila: sys::CUstream, bytes: usize) -> Result<Self> {
        let mut p = 0;
        if CHEIA.load(Ordering::Relaxed) {
            bail!("alocar na placa: out of memory (simulado)");
        }
        // SAFETY: o contexto da placa está corrente nesta thread (Gpu::ativar).
        unsafe {
            ok(sys::cuMemAlloc_v2(&mut p, bytes.max(4)), "alocar na placa").map_err(|e| anyhow!("{e} — {:.1} MB pedidos; a placa está cheia?", bytes as f64 / 1048576.0))?;
            ok(sys::cuMemsetD8Async(p, 0, bytes.max(4), fila), "zerar")?;
        }
        Ok(Self { p, bytes, ctx: ctx.clone() })
    }

    /// `n` valores f32 a partir do início + `desloc`.
    pub fn em(&self, desloc: usize) -> Ptr {
        mais(self.p, desloc)
    }

    pub fn n(&self) -> usize {
        self.bytes / 4
    }
}

impl Drop for Buf {
    fn drop(&mut self) {
        let p = self.p;
        // SAFETY: memória alocada neste contexto, liberada uma vez.
        self.ctx.com(|| unsafe { sys::cuMemFree_v2(p) });
    }
}

/// Os pesos de uma linear (ou de várias fundidas) na placa.
pub enum PesoGpu {
    Bf16(Buf),
    Q8 { w: Buf, esc: Buf },
    Q6 { w: Buf, esc: Buf },
    F32(Buf),
}

impl PesoGpu {
    pub fn bytes(&self) -> usize {
        match self {
            PesoGpu::Bf16(b) | PesoGpu::F32(b) => b.bytes,
            PesoGpu::Q8 { w, esc } | PesoGpu::Q6 { w, esc } => w.bytes + esc.bytes,
        }
    }
}

/// As chaves (ou os valores) de uma camada na placa: `[cap][cabeças_kv · d]` no formato do cache.
pub struct KvPlaca {
    pub formato: FormatoCache,
    /// valores por posição
    por_pos: usize,
    dados: Buf,
    /// Q8 e Q6: uma escala f16 por bloco de 32
    escalas: Option<Buf>,
}

impl KvPlaca {
    pub fn bytes(&self) -> usize {
        self.dados.bytes + self.escalas.as_ref().map_or(0, |e| e.bytes)
    }

    /// (dados, escalas) por posição, em bytes.
    fn bytes_por_pos(formato: FormatoCache, por_pos: usize) -> (usize, usize) {
        match formato {
            FormatoCache::F32 => (por_pos * 4, 0),
            FormatoCache::Bf16 => (por_pos * 2, 0),
            FormatoCache::Q8 => (por_pos, por_pos / BLOCO * 2),
            FormatoCache::Q6 => (por_pos / BLOCO * BYTES_Q6, por_pos / BLOCO * 2),
        }
    }

    /// Onde estão os dados.
    pub fn p(&self) -> Ptr {
        self.dados.p
    }

    fn esc(&self) -> Ptr {
        self.escalas.as_ref().map_or(0, |e| e.p)
    }
}

/// Um grafo CUDA instanciado (o corpo de um token, gravado uma vez e repetido).
pub struct Grafo {
    grafo: sys::CUgraph,
    exec: sys::CUgraphExec,
    ctx: Arc<Ctx>,
}

// SAFETY: identificadores opacos do driver.
unsafe impl Send for Grafo {}

impl Drop for Grafo {
    fn drop(&mut self) {
        let (g, e) = (self.grafo, self.exec);
        // SAFETY: grafo criado neste contexto, destruído uma vez.
        self.ctx.com(|| unsafe {
            sys::cuGraphExecDestroy(e);
            sys::cuGraphDestroy(g);
        });
    }
}

// ─── a placa ─────────────────────────────────────────────────────────────────────────────────────

struct Kernels {
    gemv_bf16: sys::CUfunction,
    gemv_q8: sys::CUfunction,
    gemv_f32: sys::CUfunction,
    gemm_bf16: sys::CUfunction,
    gemm_q8: sys::CUfunction,
    gemm_f32: sys::CUfunction,
    rmsnorm: sys::CUfunction,
    somar_norma: sys::CUfunction,
    norma_rope: sys::CUfunction,
    atencao_parcial: sys::CUfunction,
    atencao_juntar: sys::CUfunction,
    atencao_lote: sys::CUfunction,
    atencao_cheia: sys::CUfunction,
    norma_rope2d: sys::CUfunction,
    limitar: sys::CUfunction,
    gelu_mul: sys::CUfunction,
    somar_escalar: sys::CUfunction,
    softcap: sys::CUfunction,
    argmax: sys::CUfunction,
    gemv_q6: sys::CUfunction,
    gemm_q6: sys::CUfunction,
    /// por formato compacto do cache: bf16, Q8, Q6 (ver `compacto`)
    kv_gravar: [sys::CUfunction; 3],
    atencao_parcial_kv: [sys::CUfunction; 3],
    atencao_lote_kv: [sys::CUfunction; 3],
}

/// O lugar do formato nos kernels por formato; `None` = f32, que usa os kernels de sempre.
fn compacto(f: FormatoCache) -> Option<usize> {
    match f {
        FormatoCache::F32 => None,
        FormatoCache::Bf16 => Some(0),
        FormatoCache::Q8 => Some(1),
        FormatoCache::Q6 => Some(2),
    }
}

/// Chave do cache de pesos: endereços das matrizes na RAM + impressão digital.
type Chave = (Vec<usize>, u64);

pub struct Gpu {
    pub indice: u32,
    ctx: Arc<Ctx>,
    fila: sys::CUstream,
    modulo: sys::CUmodule,
    k: Kernels,
    pesos: Mutex<HashMap<Chave, Arc<PesoGpu>>>,
    vetores: Mutex<HashMap<(usize, usize), Arc<Buf>>>,
    bytes_pesos: AtomicU64,
    /// rascunho da linear a linear: (entrada, saída), crescem quando falta
    rascunho: Mutex<Option<(Buf, Buf)>>,
}

// SAFETY: contexto/fila do driver usados por uma thread de cada vez (o executor da instância).
unsafe impl Send for Gpu {}
unsafe impl Sync for Gpu {}

macro_rules! args {
    ($($a:expr),* $(,)?) => { [$(&$a as *const _ as *mut c_void),*] };
}
pub(crate) use args;

/// Um fatbin a mais (os kernels do 3D), carregado por quem usa e solto ao sair.
pub(crate) struct Modulo {
    m: sys::CUmodule,
    /// na ordem dos nomes pedidos
    pub f: Vec<sys::CUfunction>,
    ctx: Arc<Ctx>,
}

// SAFETY: identificadores do driver.
unsafe impl Send for Modulo {}
unsafe impl Sync for Modulo {}

impl Drop for Modulo {
    fn drop(&mut self) {
        let m = self.m;
        // SAFETY: carregado em `Gpu::modulo`, solto uma vez.
        self.ctx.com(|| unsafe { sys::cuModuleUnload(m) });
    }
}

impl Gpu {
    /// A placa `indice` (ordem do barramento PCI). O contexto fica corrente nesta thread.
    pub fn novo(indice: u32) -> Result<Self> {
        iniciar()?;
        conferir_driver()?;
        if !placas().iter().any(|p| p.indice == indice) {
            bail!("a placa {indice} não existe ou não é compatível (precisa de uma NVIDIA RTX 20xx/GTX 16xx ou mais nova)");
        }
        let mut dev = 0;
        let mut ctx = std::ptr::null_mut();
        let mut fila = std::ptr::null_mut();
        let mut modulo = std::ptr::null_mut();
        // SAFETY: inicialização padrão do driver; o fatbin é estático e vive o programa inteiro.
        unsafe {
            ok(sys::cuDeviceGet(&mut dev, indice as i32), "cuDeviceGet")?;
            ok(sys::cuDevicePrimaryCtxRetain(&mut ctx, dev), "contexto")?;
            ok(sys::cuCtxSetCurrent(ctx), "contexto")?;
            ok(sys::cuStreamCreate(&mut fila, sys::CUstream_flags_enum::CU_STREAM_NON_BLOCKING as u32), "fila")?;
            ok(sys::cuModuleLoadData(&mut modulo, FATBIN.as_ptr().cast()), "carregar os kernels")?;
        }
        let f = |nome: &str| -> Result<sys::CUfunction> {
            let mut func = std::ptr::null_mut();
            let c = std::ffi::CString::new(nome).expect("nome");
            // SAFETY: módulo carregado acima.
            ok(unsafe { sys::cuModuleGetFunction(&mut func, modulo, c.as_ptr()) }, nome)?;
            Ok(func)
        };
        let k = Kernels {
            gemv_bf16: f("gemv_bf16")?,
            gemv_q8: f("gemv_q8")?,
            gemv_f32: f("gemv_f32")?,
            gemm_bf16: f("gemm_bf16")?,
            gemm_q8: f("gemm_q8")?,
            gemm_f32: f("gemm_f32")?,
            rmsnorm: f("rmsnorm")?,
            somar_norma: f("somar_norma")?,
            norma_rope: f("norma_rope")?,
            atencao_parcial: f("atencao_parcial")?,
            atencao_juntar: f("atencao_juntar")?,
            atencao_lote: f("atencao_lote")?,
            atencao_cheia: f("atencao_cheia")?,
            norma_rope2d: f("norma_rope2d")?,
            limitar: f("limitar")?,
            argmax: f("argmax")?,
            gelu_mul: f("gelu_mul")?,
            somar_escalar: f("somar_escalar")?,
            softcap: f("softcap")?,
            gemv_q6: f("gemv_q6")?,
            gemm_q6: f("gemm_q6")?,
            kv_gravar: [f("kv_gravar_bf16")?, f("kv_gravar_q8")?, f("kv_gravar_q6")?],
            atencao_parcial_kv: [f("atencao_parcial_bf16")?, f("atencao_parcial_q8")?, f("atencao_parcial_q6")?],
            atencao_lote_kv: [f("atencao_lote_bf16")?, f("atencao_lote_q8")?, f("atencao_lote_q6")?],
        };
        Ok(Self {
            indice,
            ctx: Arc::new(Ctx { dev, ctx }),
            fila,
            modulo,
            k,
            pesos: Mutex::default(),
            vetores: Mutex::default(),
            bytes_pesos: AtomicU64::new(0),
            rascunho: Mutex::new(None),
        })
    }

    pub(crate) fn modulo(&self, fatbin: &'static [u8], nomes: &[&str]) -> Result<Modulo> {
        self.ativar()?;
        let mut m = std::ptr::null_mut();
        // SAFETY: o fatbin é estático.
        ok(unsafe { sys::cuModuleLoadData(&mut m, fatbin.as_ptr().cast()) }, "carregar os kernels")?;
        let mut r = Modulo { m, f: Vec::new(), ctx: self.ctx.clone() };
        for n in nomes {
            let mut func = std::ptr::null_mut();
            let c = std::ffi::CString::new(*n)?;
            // SAFETY: módulo carregado acima.
            ok(unsafe { sys::cuModuleGetFunction(&mut func, m, c.as_ptr()) }, n)?;
            r.f.push(func);
        }
        Ok(r)
    }

    /// Deixa o contexto desta placa corrente na thread que chama.
    pub fn ativar(&self) -> Result<()> {
        // SAFETY: contexto válido enquanto `self` existe.
        ok(unsafe { sys::cuCtxSetCurrent(self.ctx.ctx) }, "contexto")
    }

    /// Bytes de pesos já na placa.
    pub fn bytes(&self) -> u64 {
        self.bytes_pesos.load(Ordering::Relaxed)
    }

    /// Memória (livre, total) da placa.
    pub fn memoria(&self) -> (u64, u64) {
        let (mut l, mut t) = (0usize, 0usize);
        // SAFETY: consulta com o contexto corrente.
        unsafe {
            let _ = self.ativar();
            sys::cuMemGetInfo_v2(&mut l, &mut t);
        }
        (l as u64, t as u64)
    }

    pub fn buf(&self, n_f32: usize) -> Result<Buf> {
        Buf::bytes(&self.ctx, self.fila, n_f32 * 4)
    }

    pub(crate) fn buf_de<T: Copy>(&self, v: &[T]) -> Result<Buf> {
        let b = Buf::bytes(&self.ctx, self.fila, std::mem::size_of_val(v))?;
        // SAFETY: cópia síncrona de memória da RAM do tamanho exato do buffer.
        unsafe {
            ok(sys::cuMemcpyHtoDAsync_v2(b.p, v.as_ptr().cast(), std::mem::size_of_val(v), self.fila), "subir")?;
            ok(sys::cuStreamSynchronize(self.fila), "subir")?;
        }
        Ok(b)
    }

    // ─── pesos ───────────────────────────────────────────────────────────────────────────────────

    fn digital(l: &Linear) -> (usize, u64) {
        fn amostras<T: Copy + Into<f64>>(v: &[T]) -> u64 {
            let n = v.len().max(1);
            (0..16).fold(n as u64, |h, i| {
                let x: f64 = v[(i * 7919) % n].into();
                h.wrapping_mul(0x100000001b3).wrapping_add(x.to_bits())
            })
        }
        match &l.formato {
            Formato::F32(w) => (w.as_ptr() as usize, amostras(w)),
            Formato::Bf16(w) => (w.as_ptr() as usize, amostras(w)),
            Formato::Q8 { dados, .. } => (dados.as_ptr() as usize, amostras(dados)),
            Formato::Int { dados, .. } => (dados.as_ptr() as usize, amostras(dados)),
            Formato::Q6 { dados, .. } => (dados.as_ptr() as usize, amostras(dados)),
        }
    }

    /// A linear na placa (sobe na primeira vez). bf16 → bf16, Q8 → Q8, Q6 → Q6, f32 → f32, inteiros do QAT → f32.
    pub fn peso_de(&self, l: &Linear) -> Result<Arc<PesoGpu>> {
        self.peso_fundido(&[l])
    }

    /// Várias lineares de mesma entrada numa matriz só (q/k/v, gate/up): uma chamada em vez de várias.
    pub fn peso_fundido(&self, ls: &[&Linear]) -> Result<Arc<PesoGpu>> {
        let dig: Vec<(usize, u64)> = ls.iter().map(|l| Self::digital(l)).collect();
        let chave: Chave = (dig.iter().map(|d| d.0).collect(), dig.iter().fold(0u64, |h, d| h.wrapping_mul(31).wrapping_add(d.1)));
        if let Some(p) = self.pesos.lock().unwrap().get(&chave) {
            return Ok(p.clone());
        }
        let entrada = ls[0].entrada;
        if ls.iter().any(|l| l.entrada != entrada) {
            bail!("fusão de lineares com entradas diferentes");
        }
        let todas = |f: fn(&Formato) -> bool| ls.iter().all(|l| f(&l.formato));
        let p = if todas(|f| matches!(f, Formato::Bf16(_))) {
            let mut v: Vec<u16> = Vec::new();
            for l in ls {
                let Formato::Bf16(w) = &l.formato else { unreachable!() };
                v.extend_from_slice(w);
            }
            PesoGpu::Bf16(self.buf_de(&v)?)
        } else if todas(|f| matches!(f, Formato::Q8 { .. })) {
            let (mut d, mut e): (Vec<i8>, Vec<u16>) = (Vec::new(), Vec::new());
            for l in ls {
                let Formato::Q8 { dados, escalas } = &l.formato else { unreachable!() };
                d.extend_from_slice(dados);
                e.extend_from_slice(escalas);
            }
            PesoGpu::Q8 { w: self.buf_de(&d)?, esc: self.buf_de(&e)? }
        } else if todas(|f| matches!(f, Formato::Q6 { .. })) {
            let (mut d, mut e): (Vec<u8>, Vec<u16>) = (Vec::new(), Vec::new());
            for l in ls {
                let Formato::Q6 { dados, escalas } = &l.formato else { unreachable!() };
                d.extend_from_slice(dados);
                e.extend_from_slice(escalas);
            }
            PesoGpu::Q6 { w: self.buf_de(&d)?, esc: self.buf_de(&e)? }
        } else {
            // f32, inteiros do QAT ou mistura: desquantiza para f32
            let saida: usize = ls.iter().map(|l| l.saida).sum();
            let mut v = vec![0.0f32; saida * entrada];
            let mut base = 0;
            for l in ls {
                for o in 0..l.saida {
                    l.linha(o, &mut v[(base + o) * entrada..(base + o + 1) * entrada]);
                }
                base += l.saida;
            }
            PesoGpu::F32(self.buf_de(&v)?)
        };
        self.bytes_pesos.fetch_add(p.bytes() as u64, Ordering::Relaxed);
        let p = Arc::new(p);
        self.pesos.lock().unwrap().insert(chave, p.clone());
        Ok(p)
    }

    /// Um vetor (peso de norma, frequências do RoPE) residente na placa.
    pub fn vetor_residente(&self, v: &[f32]) -> Result<Arc<Buf>> {
        let chave = (v.as_ptr() as usize, v.len());
        if let Some(b) = self.vetores.lock().unwrap().get(&chave) {
            return Ok(b.clone());
        }
        let b = Arc::new(self.buf_de(v)?);
        self.vetores.lock().unwrap().insert(chave, b.clone());
        Ok(b)
    }

    // ─── cópias e sincronização ──────────────────────────────────────────────────────────────────

    /// Copia `v` para a placa, na fila (da memória paginável o driver copia antes de voltar).
    pub fn subir(&self, destino: Ptr, v: &[f32]) -> Result<()> {
        // SAFETY: o destino tem pelo menos `v.len()` valores (quem chama garante).
        ok(unsafe { sys::cuMemcpyHtoDAsync_v2(destino, v.as_ptr().cast(), std::mem::size_of_val(v), self.fila) }, "subir")
    }

    /// Copia da placa para `v` e espera a fila inteira.
    pub fn baixar(&self, v: &mut [f32], origem: Ptr) -> Result<()> {
        // SAFETY: a origem tem pelo menos `v.len()` valores (quem chama garante).
        unsafe {
            ok(sys::cuMemcpyDtoHAsync_v2(v.as_mut_ptr().cast(), origem, std::mem::size_of_val(v), self.fila), "baixar")?;
            ok(sys::cuStreamSynchronize(self.fila), "esperar a placa")
        }
    }

    /// Cópia dentro da placa (crescer o KV cache).
    pub fn copiar(&self, destino: Ptr, origem: Ptr, n_f32: usize) -> Result<()> {
        // SAFETY: os dois lados têm `n_f32` valores.
        ok(unsafe { sys::cuMemcpyDtoDAsync_v2(destino, origem, n_f32 * 4, self.fila) }, "copiar")
    }

    /// Um cache KV zerado para `cap` posições de `por_pos` valores (cabeças de largura múltipla de 32).
    pub fn kv(&self, formato: FormatoCache, cap: usize, por_pos: usize) -> Result<KvPlaca> {
        let (bd, be) = KvPlaca::bytes_por_pos(formato, por_pos);
        let dados = Buf::bytes(&self.ctx, self.fila, cap * bd)?;
        let escalas = if be > 0 { Some(Buf::bytes(&self.ctx, self.fila, cap * be)?) } else { None };
        Ok(KvPlaca { formato, por_pos, dados, escalas })
    }

    /// O mesmo cache com lugar para `cap` posições, com as `antes` primeiras copiadas. Só enfileira: o antigo tem de
    /// viver até a fila ser esperada.
    pub fn kv_crescer(&self, kv: &KvPlaca, antes: usize, cap: usize) -> Result<KvPlaca> {
        let novo = self.kv(kv.formato, cap, kv.por_pos)?;
        let (bd, be) = KvPlaca::bytes_por_pos(kv.formato, kv.por_pos);
        // SAFETY: os dois lados têm pelo menos `antes` posições no mesmo formato.
        unsafe {
            ok(sys::cuMemcpyDtoDAsync_v2(novo.dados.p, kv.dados.p, antes * bd, self.fila), "copiar o cache")?;
            if let (Some(n), Some(v)) = (&novo.escalas, &kv.escalas) {
                ok(sys::cuMemcpyDtoDAsync_v2(n.p, v.p, antes * be, self.fila), "copiar o cache")?;
            }
        }
        Ok(novo)
    }

    pub fn esperar(&self) -> Result<()> {
        // SAFETY: fila válida.
        ok(unsafe { sys::cuStreamSynchronize(self.fila) }, "esperar a placa")
    }

    /// Grava num grafo CUDA tudo o que `f` enfileirar (nada roda agora); `rodar` repete o grafo inteiro com
    /// um lançamento só. Os argumentos dos kernels não podem mudar entre as repetições.
    pub fn gravar(&self, f: impl FnOnce() -> Result<()>) -> Result<Grafo> {
        // SAFETY: captura na fila desta placa; o grafo é destruído se algo falhar.
        unsafe {
            ok(sys::cuStreamBeginCapture_v2(self.fila, sys::CUstreamCaptureMode::CU_STREAM_CAPTURE_MODE_RELAXED), "gravar grafo")?;
            let r = f();
            let mut grafo = std::ptr::null_mut();
            let fim = ok(sys::cuStreamEndCapture(self.fila, &mut grafo), "gravar grafo");
            if let Err(e) = r.and(fim) {
                if !grafo.is_null() {
                    sys::cuGraphDestroy(grafo);
                }
                return Err(e);
            }
            let mut exec = std::ptr::null_mut();
            ok(sys::cuGraphInstantiateWithFlags(&mut exec, grafo, 0), "instanciar grafo")?;
            Ok(Grafo { grafo, exec, ctx: self.ctx.clone() })
        }
    }

    pub fn rodar(&self, g: &Grafo) -> Result<()> {
        // SAFETY: grafo instanciado nesta placa.
        ok(unsafe { sys::cuGraphLaunch(g.exec, self.fila) }, "rodar grafo")
    }

    // ─── kernels ─────────────────────────────────────────────────────────────────────────────────

    pub(crate) fn lancar(&self, f: sys::CUfunction, grade: (u32, u32), bloco: u32, args: &mut [*mut c_void]) -> Result<()> {
        // SAFETY: os argumentos casam com a assinatura do kernel (cada lançador abaixo monta os seus).
        ok(unsafe { sys::cuLaunchKernel(f, grade.0, grade.1, 1, bloco, 1, 1, 0, self.fila, args.as_mut_ptr(), std::ptr::null_mut()) }, "kernel")
    }

    /// z = W·x (1 token). Um warp por saída.
    pub fn r_gemv(&self, z: Ptr, w: &PesoGpu, x: Ptr, entrada: usize, saida: usize) -> Result<()> {
        let (e, s) = (entrada as i32, saida as i32);
        let grade = ((saida * 32).div_ceil(256) as u32, 1);
        match w {
            PesoGpu::Bf16(b) => self.lancar(self.k.gemv_bf16, grade, 256, &mut args![z, b.p, x, e, s]),
            PesoGpu::Q8 { w, esc } => self.lancar(self.k.gemv_q8, grade, 256, &mut args![z, w.p, esc.p, x, e, s]),
            PesoGpu::Q6 { w, esc } => self.lancar(self.k.gemv_q6, grade, 256, &mut args![z, w.p, esc.p, x, e, s]),
            PesoGpu::F32(b) => self.lancar(self.k.gemv_f32, grade, 256, &mut args![z, b.p, x, e, s]),
        }
    }

    /// Y = X·Wᵀ para `tokens` linhas (prefill).
    pub fn r_gemm(&self, y: Ptr, w: &PesoGpu, x: Ptr, entrada: usize, saida: usize, tokens: usize) -> Result<()> {
        let (e, s, t) = (entrada as i32, saida as i32, tokens as i32);
        let grade = (saida.div_ceil(64) as u32, tokens.div_ceil(64) as u32);
        match w {
            PesoGpu::Bf16(b) => self.lancar(self.k.gemm_bf16, grade, 256, &mut args![y, b.p, x, e, s, t]),
            PesoGpu::Q8 { w, esc } => self.lancar(self.k.gemm_q8, grade, 256, &mut args![y, w.p, esc.p, x, e, s, t]),
            PesoGpu::Q6 { w, esc } => self.lancar(self.k.gemm_q6, grade, 256, &mut args![y, w.p, esc.p, x, e, s, t]),
            PesoGpu::F32(b) => self.lancar(self.k.gemm_f32, grade, 256, &mut args![y, b.p, x, e, s, t]),
        }
    }

    /// Y = X·Wᵀ com o peso f32 num endereço qualquer da placa.
    pub(crate) fn r_gemm_f32(&self, y: Ptr, w: Ptr, x: Ptr, entrada: usize, saida: usize, tokens: usize) -> Result<()> {
        let (e, s, t) = (entrada as i32, saida as i32, tokens as i32);
        self.lancar(self.k.gemm_f32, (saida.div_ceil(64) as u32, tokens.div_ceil(64) as u32), 256, &mut args![y, w, x, e, s, t])
    }

    /// Linear: gemv para 1 token, gemm para vários.
    pub fn r_linear(&self, y: Ptr, w: &PesoGpu, x: Ptr, entrada: usize, saida: usize, tokens: usize) -> Result<()> {
        if tokens == 1 { self.r_gemv(y, w, x, entrada, saida) } else { self.r_gemm(y, w, x, entrada, saida, tokens) }
    }

    /// y = w ⊙ rmsnorm(a·x), por linha de `n`.
    #[allow(clippy::too_many_arguments)]
    pub fn r_rmsnorm(&self, y: Ptr, x: Ptr, w: Ptr, linhas: usize, n: usize, eps: f32, a: f32) -> Result<()> {
        let n = n as i32;
        self.lancar(self.k.rmsnorm, (linhas as u32, 1), 256, &mut args![y, x, w, n, eps, a])
    }

    /// x = (x + w ⊙ rmsnorm(r)) · s, por linha de `n`.
    #[allow(clippy::too_many_arguments)]
    pub fn r_somar_norma(&self, x: Ptr, r: Ptr, w: Ptr, linhas: usize, n: usize, eps: f32, s: f32) -> Result<()> {
        let n = n as i32;
        self.lancar(self.k.somar_norma, (linhas as u32, 1), 256, &mut args![x, r, w, n, eps, s])
    }

    /// Norma por cabeça + RoPE (ver o kernel). `w` / `inv_freq` = 0: sem peso / sem giro. `pos_placa` = 0:
    /// posição `pos0 + t`; senão lida da placa.
    #[allow(clippy::too_many_arguments)]
    pub fn r_norma_rope(
        &self,
        y: Ptr,
        x: Ptr,
        passo_x: usize,
        w: Ptr,
        inv_freq: Ptr,
        (tokens, cabecas, d): (usize, usize, usize),
        eps: f32,
        (pos_placa, pos0, linha_e_pos): (Ptr, usize, bool),
    ) -> Result<()> {
        let (px, c, dd, p0, le) = (passo_x as i32, cabecas as i32, d as i32, pos0 as i32, i32::from(linha_e_pos));
        self.lancar(self.k.norma_rope, ((tokens * cabecas) as u32, 1), 128, &mut args![y, x, px, w, inv_freq, c, dd, eps, pos_placa, p0, le])
    }

    /// Atenção de 1 token (decode) em `partes` pedaços da faixa `[ini, fim)` lida de `faixa` na placa; `parc`
    /// = rascunho `(acc [nq·partes·d], ml [nq·partes·2])`.
    #[allow(clippy::too_many_arguments)]
    pub fn r_atencao(&self, o: Ptr, q: Ptr, kc: Ptr, vc: Ptr, (nq, nkv, d): (usize, usize, usize), faixa: Ptr, escala: f32, partes: usize, parc: (Ptr, Ptr)) -> Result<()> {
        let (a, b, c) = (nq as i32, nkv as i32, d as i32);
        self.lancar(self.k.atencao_parcial, (nq as u32, partes as u32), 128, &mut args![parc.0, parc.1, q, kc, vc, a, b, c, faixa, escala])?;
        let s = partes as i32;
        self.lancar(self.k.atencao_juntar, (nq as u32, 1), 256, &mut args![o, parc.0, parc.1, c, s])
    }

    /// Atenção causal de `tokens` queries (prefill) nas posições `pos0..`, com janela (0 = sem).
    #[allow(clippy::too_many_arguments)]
    pub fn r_atencao_lote(&self, o: Ptr, q: Ptr, kc: Ptr, vc: Ptr, (nq, nkv, d): (usize, usize, usize), tokens: usize, pos0: usize, janela: usize, escala: f32) -> Result<()> {
        let (a, b, c, p, j) = (nq as i32, nkv as i32, d as i32, pos0 as i32, janela as i32);
        self.lancar(self.k.atencao_lote, (nq as u32, tokens as u32), 128, &mut args![o, q, kc, vc, a, b, c, p, j, escala])
    }

    /// Guarda `x` (`[tokens, cabeças · d]`, f32) nas linhas `pos + t` do cache, no formato dele (não serve para f32: ali a
    /// norma já escreve na linha certa). Posição como em [`Self::r_norma_rope`].
    pub fn r_kv_gravar(&self, kv: &KvPlaca, x: Ptr, (tokens, cabecas, d): (usize, usize, usize), (pos_placa, pos0): (Ptr, usize)) -> Result<()> {
        let Some(i) = compacto(kv.formato) else { bail!("o cache em f32 não passa por aqui") };
        let (dados, esc, c, dd, p0) = (kv.p(), kv.esc(), cabecas as i32, d as i32, pos0 as i32);
        self.lancar(self.k.kv_gravar[i], ((tokens * cabecas) as u32, 1), 256, &mut args![dados, esc, x, c, dd, pos_placa, p0])
    }

    /// [`Self::r_atencao`] com o cache no formato em que estiver.
    #[allow(clippy::too_many_arguments)]
    pub fn r_atencao_kv(&self, o: Ptr, q: Ptr, (k, v): (&KvPlaca, &KvPlaca), (nq, nkv, d): (usize, usize, usize), faixa: Ptr, escala: f32, partes: usize, parc: (Ptr, Ptr)) -> Result<()> {
        let Some(i) = compacto(k.formato) else {
            return self.r_atencao(o, q, k.p(), v.p(), (nq, nkv, d), faixa, escala, partes, parc);
        };
        let (a, b, c, s) = (nq as i32, nkv as i32, d as i32, partes as i32);
        let (kd, ke, vd, ve) = (k.p(), k.esc(), v.p(), v.esc());
        self.lancar(self.k.atencao_parcial_kv[i], (nq as u32, partes as u32), 128, &mut args![parc.0, parc.1, q, kd, ke, vd, ve, a, b, c, faixa, escala])?;
        self.lancar(self.k.atencao_juntar, (nq as u32, 1), 256, &mut args![o, parc.0, parc.1, c, s])
    }

    /// [`Self::r_atencao_lote`] com o cache no formato em que estiver.
    #[allow(clippy::too_many_arguments)]
    pub fn r_atencao_lote_kv(&self, o: Ptr, q: Ptr, (k, v): (&KvPlaca, &KvPlaca), (nq, nkv, d): (usize, usize, usize), tokens: usize, pos0: usize, janela: usize, escala: f32) -> Result<()> {
        let Some(i) = compacto(k.formato) else {
            return self.r_atencao_lote(o, q, k.p(), v.p(), (nq, nkv, d), tokens, pos0, janela, escala);
        };
        let (a, b, c, p, j) = (nq as i32, nkv as i32, d as i32, pos0 as i32, janela as i32);
        let (kd, ke, vd, ve) = (k.p(), k.esc(), v.p(), v.esc());
        self.lancar(self.k.atencao_lote_kv[i], (nq as u32, tokens as u32), 128, &mut args![o, q, kd, ke, vd, ve, a, b, c, p, j, escala])
    }

    /// Atenção bidirecional entre `n` posições (torre de visão), da RAM para a RAM: `q`, `k`, `v` `[n, nh·d]`.
    #[allow(clippy::too_many_arguments)]
    pub fn atencao_cheia(&self, q: &[f32], k: &[f32], v: &[f32], n: usize, nh: usize, d: usize) -> Result<Vec<f32>> {
        self.ativar()?;
        let tam = n * nh * d;
        let (bq, bk, bv, bo) = (self.buf(tam)?, self.buf(tam)?, self.buf(tam)?, self.buf(tam)?);
        self.subir(bq.p, q)?;
        self.subir(bk.p, k)?;
        self.subir(bv.p, v)?;
        self.r_atencao_cheia(bo.p, bq.p, bk.p, bv.p, n, nh, d)?;
        let mut o = vec![0.0f32; tam];
        self.baixar(&mut o, bo.p)?;
        Ok(o)
    }

    /// Atenção bidirecional entre `n` posições, na placa (escala 1).
    #[allow(clippy::too_many_arguments)]
    pub fn r_atencao_cheia(&self, o: Ptr, q: Ptr, k: Ptr, v: Ptr, n: usize, nh: usize, d: usize) -> Result<()> {
        let (h, dd, nn, esc) = (nh as i32, d as i32, n as i32, 1.0f32);
        self.lancar(self.k.atencao_cheia, (n as u32, nh as u32), 128, &mut args![o, q, k, v, h, dd, nn, esc])
    }

    /// Atenção sem máscara de `nq` posições sobre outras `nk`: `q` `[nq, nh·d]`, `k` e `v` `[nk, nh·d]`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn r_atencao_cruzada(&self, o: Ptr, q: Ptr, k: Ptr, v: Ptr, (nq, nk): (usize, usize), nh: usize, d: usize, escala: f32) -> Result<()> {
        let (h, dd, nn) = (nh as i32, d as i32, nk as i32);
        self.lancar(self.k.atencao_cheia, (nq as u32, nh as u32), 128, &mut args![o, q, k, v, h, dd, nn, escala])
    }

    /// Visão: norma por cabeça + RoPE 2D (`w` = 0: só a norma).
    #[allow(clippy::too_many_arguments)]
    pub fn r_norma_rope2d(&self, y: Ptr, x: Ptr, w: Ptr, (cs, sn): (Ptr, Ptr), n: usize, nh: usize, d: usize, f: usize, eps: f32) -> Result<()> {
        let (h, dd, ff) = (nh as i32, d as i32, f as i32);
        self.lancar(self.k.norma_rope2d, ((n * nh) as u32, 1), 64, &mut args![y, x, w, cs, sn, h, dd, ff, eps])
    }

    /// y = clamp(x, lo, hi).
    pub fn r_limitar(&self, y: Ptr, x: Ptr, n: usize, lo: f32, hi: f32) -> Result<()> {
        let nn = n as i32;
        self.lancar(self.k.limitar, (n.div_ceil(256) as u32, 1), 256, &mut args![y, x, nn, lo, hi])
    }

    /// y[r][i] = gelu_tanh(g[r·gp + i]) · u[r·up + i].
    #[allow(clippy::too_many_arguments)]
    pub fn r_gelu_mul(&self, y: Ptr, (g, gp): (Ptr, usize), (u, up): (Ptr, usize), linhas: usize, n: usize) -> Result<()> {
        let k = (2.0f32 / std::f32::consts::PI).sqrt();
        let (gp, up, l, nn) = (gp as i32, up as i32, linhas as i32, n as i32);
        self.lancar(self.k.gelu_mul, ((linhas * n).div_ceil(256) as u32, 1), 256, &mut args![y, g, gp, u, up, l, nn, k])
    }

    /// y = (a + b) · c.
    pub fn r_somar_escalar(&self, y: Ptr, a: Ptr, b: Ptr, n: usize, c: f32) -> Result<()> {
        let nn = n as i32;
        self.lancar(self.k.somar_escalar, (n.div_ceil(256) as u32, 1), 256, &mut args![y, a, b, nn, c])
    }

    /// l = tanh(l / cap) · cap.
    /// saida[0] = argmax(x[0..n)) em float (o 1º índice do maior; igual ao `ops::argmax`).
    pub fn r_argmax(&self, x: Ptr, n: usize, saida: Ptr) -> Result<()> {
        let nn = n as i32;
        self.lancar(self.k.argmax, (1, 1), 1024, &mut args![x, nn, saida])
    }

    pub fn r_softcap(&self, l: Ptr, n: usize, cap: f32) -> Result<()> {
        let nn = n as i32;
        self.lancar(self.k.softcap, (n.div_ceil(256) as u32, 1), 256, &mut args![l, nn, cap])
    }

    /// Rascunho da linear a linear com pelo menos (entrada, saída) valores.
    fn rascunho(&self, n_x: usize, n_y: usize) -> Result<std::sync::MutexGuard<'_, Option<(Buf, Buf)>>> {
        let mut g = self.rascunho.lock().unwrap();
        let precisa = g.as_ref().is_none_or(|(x, y)| x.n() < n_x || y.n() < n_y);
        if precisa {
            let (ax, ay) = g.as_ref().map(|(x, y)| (x.n(), y.n())).unwrap_or((0, 0));
            *g = Some((self.buf(n_x.max(ax).next_power_of_two())?, self.buf(n_y.max(ay).next_power_of_two())?));
        }
        Ok(g)
    }

    /// Um kernel mínimo, sem esperar: mantém a placa fora do modo de economia entre um pedido e outro (no
    /// modo de economia os primeiros tokens do próximo pedido saem mais devagar, enquanto o clock sobe).
    pub fn cutucar(&self) -> Result<()> {
        self.ativar()?;
        let g = self.rascunho(256, 256)?;
        let (_, by) = g.as_ref().expect("rascunho");
        self.r_softcap(by.p, 256, 30.0)
    }

    fn linear_placa(&self, x: &[f32], t: usize, w: &PesoGpu, entrada: usize, saida: usize) -> Result<Vec<f32>> {
        self.ativar()?;
        let g = self.rascunho(t * entrada, t * saida)?;
        let (bx, by) = g.as_ref().expect("rascunho");
        self.subir(bx.p, x)?;
        self.r_linear(by.p, w, bx.p, entrada, saida, t)?;
        let mut y = vec![0.0f32; t * saida];
        self.baixar(&mut y, by.p)?;
        Ok(y)
    }
}

impl Drop for Gpu {
    fn drop(&mut self) {
        // os pesos caem aqui; o contexto só é solto quando o último buffer (KV de sessão) cair também
        self.pesos.lock().unwrap().clear();
        self.vetores.lock().unwrap().clear();
        self.rascunho.lock().unwrap().take();
        let (m, f) = (self.modulo, self.fila);
        // SAFETY: recursos criados em `novo`.
        self.ctx.com(|| unsafe {
            sys::cuModuleUnload(m);
            sys::cuStreamDestroy_v2(f);
        });
    }
}

impl Calculo for Gpu {
    fn gpu(&self) -> Option<&Gpu> {
        Some(self)
    }

    fn linear(&self, x: &[f32], t: usize, l: &Linear) -> Vec<f32> {
        let mut xs = x.to_vec();
        srq(&mut xs, l.srq_entrada);
        let w = self.peso_de(l).expect("peso na placa");
        let mut y = self.linear_placa(&xs, t, &w, l.entrada, l.saida).expect("linear na placa");
        srq(&mut y, l.srq_saida);
        y
    }

    /// Mesma entrada: funde (uma ida à placa) — quando o SRQ da entrada é o mesmo em todas.
    fn lineares(&self, x: &[f32], t: usize, ls: &[&Linear]) -> Vec<Vec<f32>> {
        if ls.len() < 2 || ls.iter().any(|l| l.srq_entrada != ls[0].srq_entrada) {
            return ls.iter().map(|l| self.linear(x, t, l)).collect();
        }
        let mut xs = x.to_vec();
        srq(&mut xs, ls[0].srq_entrada);
        let w = self.peso_fundido(ls).expect("pesos fundidos na placa");
        let total: usize = ls.iter().map(|l| l.saida).sum();
        let y = self.linear_placa(&xs, t, &w, ls[0].entrada, total).expect("linear na placa");
        let mut base = 0;
        ls.iter()
            .map(|l| {
                let mut out = vec![0.0f32; t * l.saida];
                for ti in 0..t {
                    out[ti * l.saida..(ti + 1) * l.saida].copy_from_slice(&y[ti * total + base..ti * total + base + l.saida]);
                }
                base += l.saida;
                srq(&mut out, l.srq_saida);
                out
            })
            .collect()
    }
}
