//! Lineares na GPU com o `cutile` (CUDA Rust da NVIDIA, trilha "tile").
//!
//! O que vai para a placa: TODAS as lineares (≈ 95% das contas) e a cabeça de saída. Normas, atenção,
//! convolução e regra delta ficam na CPU nesta etapa — cada uma migra depois, conferida contra `ops`.
//!
//! Os pesos sobem UMA vez (no primeiro uso) e ficam residentes, identificados pelo endereço da matriz na
//! RAM + impressão digital. Pesos **bf16 ficam bf16 na placa** (metade da memória e dos bytes lidos por
//! token): os kernels `*_bf16` convertem cada fatia para f32 (`convert_tile`) e fazem a conta em f32 —
//! a conversão é exata, então o resultado é o mesmo de subir em f32.
//!
//! `gemm` (vários tokens): Z = X·Y em tiles 16×16×8 com `mma`; calculamos `y = x·Wᵀ` como `(W·xᵀ)ᵀ`, para
//! o peso entrar como está no arquivo e só a ativação (pequena) ser transposta. `gemv` (1 token): matriz ×
//! vetor em tiles 16×128, sem completar nada até 16 colunas. Cada chamada: uma sincronização só.
//!
//! Pesos inteiros (Gemma QAT) são desquantizados para f32 ao subir; o SRQ continua na CPU, antes e depois.

use crate::comum::{Calculo, Formato, Linear, srq};
use crate::ops;
use anyhow::{Result, anyhow};
use cutile::prelude::*;
use half::bf16;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

#[cutile::module]
mod kernels {
    use cutile::core::*;

    /// Z = X·Y. Cada bloco calcula um tile BM×BN de Z, percorrendo K em passos de BK com `mma`.
    #[cutile::entry()]
    fn gemm<E: ElementType, const BM: i32, const BN: i32, const BK: i32, const K: i32>(
        z: &mut Tensor<E, { [BM, BN] }>,
        x: &Tensor<E, { [-1, K] }>,
        y: &Tensor<E, { [K, -1] }>,
    ) {
        let px = x.partition(shape![BM, BK]);
        let py = y.partition(shape![BK, BN]);
        let pid: (i32, i32, i32) = get_tile_block_id();
        let mut tz = load_tile_mut(z);
        for i in 0i32..(K / BK) {
            let tx = px.load([pid.0, i]);
            let ty = py.load([i, pid.1]);
            tz = mma(tx, ty, tz);
        }
        z.store(tz);
    }

    /// O mesmo `gemm` com o peso (`w`) em bf16: cada fatia é convertida para f32 antes do `mma`.
    /// Tiles fixos 16×16×8 (com tamanhos genéricos o JIT misturava `[BM]` e `[16]`).
    #[cutile::entry()]
    fn gemm_bf16<const K: i32>(z: &mut Tensor<f32, { [16, 16] }>, w: &Tensor<bf16, { [-1, K] }>, y: &Tensor<f32, { [K, -1] }>) {
        let pw = w.partition(shape![16, 8]);
        let py = y.partition(shape![8, 16]);
        let pid: (i32, i32, i32) = get_tile_block_id();
        let mut tz = load_tile_mut(z);
        for i in 0i32..(K / 8) {
            let tw: Tile<bf16, { [16, 8] }> = pw.load([pid.0, i]);
            let twf: Tile<f32, { [16, 8] }> = convert_tile(tw);
            let ty: Tile<f32, { [8, 16] }> = py.load([i, pid.1]);
            tz = mma(twf, ty, tz);
        }
        z.store(tz);
    }

    /// z = W·x (matriz × VETOR) — o decode: 1 token por vez. Cada bloco calcula 16 saídas: percorre K em
    /// fatias de 128, multiplica a fatia de W pela fatia de x (repetida nas 16 linhas) e soma na linha.
    #[cutile::entry()]
    fn gemv<const K: i32>(z: &mut Tensor<f32, { [16] }>, w: &Tensor<f32, { [-1, K] }>, x: &Tensor<f32, { [K] }>) {
        let pw = w.partition(shape![16, 128]);
        let px = x.partition(shape![128]);
        let pid: (i32, i32, i32) = get_tile_block_id();
        let mut acc: Tile<f32, { [16] }> = constant(0.0f32, shape![16]);
        for i in 0i32..(K / 128) {
            let tw: Tile<f32, { [16, 128] }> = pw.load([pid.0, i]);
            let tx: Tile<f32, { [128] }> = px.load([i]);
            let txb: Tile<f32, { [16, 128] }> = tx.reshape(shape![1, 128]).broadcast(shape![16, 128]);
            let parcial: Tile<f32, { [16] }> = reduce_sum(tw * txb, 1i32);
            acc = acc + parcial;
        }
        z.store(acc);
    }

    /// O mesmo `gemv` com o peso em bf16 — no decode, que relê todos os pesos a cada token, é aqui que
    /// a metade dos bytes vira velocidade.
    #[cutile::entry()]
    fn gemv_bf16<const K: i32>(z: &mut Tensor<f32, { [16] }>, w: &Tensor<bf16, { [-1, K] }>, x: &Tensor<f32, { [K] }>) {
        let pw = w.partition(shape![16, 128]);
        let px = x.partition(shape![128]);
        let pid: (i32, i32, i32) = get_tile_block_id();
        let mut acc: Tile<f32, { [16] }> = constant(0.0f32, shape![16]);
        for i in 0i32..(K / 128) {
            let tw: Tile<bf16, { [16, 128] }> = pw.load([pid.0, i]);
            let twf: Tile<f32, { [16, 128] }> = convert_tile(tw);
            let tx: Tile<f32, { [128] }> = px.load([i]);
            let txb: Tile<f32, { [16, 128] }> = tx.reshape(shape![1, 128]).broadcast(shape![16, 128]);
            let parcial: Tile<f32, { [16] }> = reduce_sum(twf * txb, 1i32);
            acc = acc + parcial;
        }
        z.store(acc);
    }
}

const BM: usize = 16;
const BN: usize = 16;
const BK: usize = 8;
/// gemv: 16 saídas por bloco, fatias de 128 na entrada
const GV_BM: usize = 16;
const GV_BK: usize = 128;

/// Perfil do gemv por forma (entrada, saida) → [chamadas, ms subir x, ms alocar z, ms kernel, ms baixar z].
static TEMPOS: Mutex<Option<HashMap<(usize, usize), [f64; 5]>>> = Mutex::new(None);
static PERFIL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Liga/desliga o modo de perfil do gemv (só investigação: deixa cada chamada mais lenta).
pub fn perfil(ligado: bool) {
    PERFIL.store(ligado, Ordering::Relaxed);
}
fn perfil_ligado() -> bool {
    PERFIL.load(Ordering::Relaxed)
}
/// Tempos acumulados no modo de perfil: ((entrada, saida), [chamadas, subir, alocar, kernel, baixar]).
pub fn tempos_perfil() -> Vec<((usize, usize), [f64; 5])> {
    TEMPOS.lock().unwrap().as_ref().map(|m| m.iter().map(|(k, v)| (*k, *v)).collect()).unwrap_or_default()
}

/// Uma matriz na placa, no formato em que foi guardada.
#[derive(Clone)]
pub(crate) enum PesoGpu {
    F32(Arc<Tensor<f32>>),
    Bf16(Arc<Tensor<bf16>>),
}

/// O que subir para a placa.
enum Origem {
    F32(Vec<f32>),
    Bf16(Vec<u16>),
}

pub struct Gpu {
    /// endereço da matriz na RAM → (impressão digital, bytes na placa, a matriz `[saida, entrada]`)
    pesos: Mutex<HashMap<usize, (Digital, (usize, usize), u64, PesoGpu)>>,
    bytes: AtomicU64,
    /// a fila (stream) do forward residente: tudo enfileirado nela, em ordem, sem sincronizar
    pub(crate) fila: Arc<cutile::cuda_core::Stream>,
}

/// Impressão digital de uma matriz: tamanho + 16 amostras dos bytes. O endereço sozinho não basta — uma
/// matriz liberada e outra alocada no MESMO endereço fariam a GPU usar o peso velho (aconteceu no teste).
#[derive(PartialEq, Eq, Clone, Copy)]
struct Digital([u64; 17]);

impl Digital {
    fn de(bytes: &[u8]) -> Self {
        let mut d = [0u64; 17];
        d[0] = bytes.len() as u64;
        if !bytes.is_empty() {
            for (i, v) in d[1..].iter_mut().enumerate() {
                let p = (bytes.len() - 1) * i / 15;
                let fim = (p + 8).min(bytes.len());
                *v = bytes[p..fim].iter().fold(0u64, |a, &b| (a << 8) | b as u64);
            }
        }
        Self(d)
    }
}

fn como_bytes<T>(v: &[T]) -> &[u8] {
    // SAFETY: f32/u16 não têm padding; ler como bytes é sempre válido.
    unsafe { std::slice::from_raw_parts(v.as_ptr().cast::<u8>(), std::mem::size_of_val(v)) }
}

fn bytes_de(l: &Linear) -> &[u8] {
    match &l.formato {
        Formato::F32(w) => como_bytes(w),
        Formato::Bf16(w) => como_bytes(w),
        Formato::Int { dados, .. } => dados,
        // SAFETY: i8 e u8 têm o mesmo layout
        Formato::Q8 { dados, .. } => unsafe { std::slice::from_raw_parts(dados.as_ptr().cast::<u8>(), dados.len()) },
        Formato::Q6 { dados, .. } => dados,
    }
}

/// Cache em disco dos kernels compilados (cubin): sem ele, cada processo novo recompila tudo (~1 min no
/// Gemma). Pasta: `MOTOR_CACHE_JIT`, senão `/target/cutile-jit` (o volume do container de
/// desenvolvimento, que o motor também monta). Sem pasta utilizável, segue só com o cache em memória.
fn ligar_cache_jit() {
    use std::sync::Once;
    static UMA_VEZ: Once = Once::new();
    UMA_VEZ.call_once(|| {
        let pasta = std::env::var_os("MOTOR_CACHE_JIT").map(std::path::PathBuf::from).or_else(|| {
            let alvo = std::path::Path::new("/target");
            alvo.is_dir().then(|| alvo.join("cutile-jit"))
        });
        let Some(pasta) = pasta else { return };
        // privada (0700): o cutile recusa pasta de cache que outros usuários possam escrever
        #[cfg(unix)]
        {
            use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
            let _ = std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&pasta);
            let _ = std::fs::set_permissions(&pasta, std::fs::Permissions::from_mode(0o700));
        }
        match cutile::jit_cache::FileSystemJitStore::new(&pasta) {
            Ok(loja) => cutile::jit_cache::enable(Arc::new(loja)),
            Err(e) => eprintln!("cache JIT em disco desligado ({}): {e}", pasta.display()),
        }
    });
}

pub(crate) fn erro<E: std::fmt::Debug>(e: E) -> anyhow::Error {
    anyhow!("cutile: {e:?}")
}

impl Gpu {
    /// Abre a placa (falha aqui, não no meio de um pedido, se não houver GPU utilizável).
    pub fn novo() -> Result<Self> {
        api::zeros::<f32>(&[BM]).sync().map_err(erro)?;
        ligar_cache_jit();
        let fila = cutile::cuda_async::device_context::with_default_device_policy(|p| p.next_stream()).map_err(erro)?.map_err(erro)?;
        Ok(Self { pesos: Mutex::default(), bytes: AtomicU64::new(0), fila })
    }

    /// Memória ocupada na placa pelos pesos residentes.
    pub fn bytes_residentes(&self) -> u64 {
        self.bytes.load(Ordering::Relaxed)
    }

    /// A matriz `chave` na placa; sobe com `gerar()` na primeira vez (ou se a impressão digital mudou).
    fn residente(&self, chave: usize, digital: Digital, saida: usize, entrada: usize, gerar: impl FnOnce() -> Origem) -> Result<PesoGpu> {
        if let Some((d, forma, _, t)) = self.pesos.lock().unwrap().get(&chave) {
            // mesma impressão digital E mesma forma: duas matrizes de mesmo tamanho e conteúdo, com formas
            // diferentes (256×1536 × 1536×256), eram confundidas — o perfil pegou
            if *d == digital && *forma == (saida, entrada) {
                return Ok(t.clone());
            }
        }
        let (peso, bytes) = match gerar() {
            Origem::F32(v) => {
                let t: Arc<Tensor<f32>> =
                    api::copy_host_vec_to_device(&Arc::new(v)).sync().map_err(erro)?.reshape(&[saida, entrada]).map_err(erro)?.into();
                (PesoGpu::F32(t), saida * entrada * 4)
            }
            Origem::Bf16(v) => {
                let host: Vec<bf16> = v.into_iter().map(bf16::from_bits).collect();
                let t: Arc<Tensor<bf16>> =
                    api::copy_host_vec_to_device(&Arc::new(host)).sync().map_err(erro)?.reshape(&[saida, entrada]).map_err(erro)?.into();
                (PesoGpu::Bf16(t), saida * entrada * 2)
            }
        };
        if let Some((_, _, velhos, _)) = self.pesos.lock().unwrap().insert(chave, (digital, (saida, entrada), bytes as u64, peso.clone())) {
            self.bytes.fetch_sub(velhos, Ordering::Relaxed);
        }
        self.bytes.fetch_add(bytes as u64, Ordering::Relaxed);
        Ok(peso)
    }

    /// A linear na placa: bf16 sobe bf16; f32 sobe f32; inteiros sobem desquantizados (f32).
    pub(crate) fn peso_de(&self, l: &Linear) -> Result<PesoGpu> {
        let b = bytes_de(l);
        self.residente(b.as_ptr() as usize, Digital::de(b), l.saida, l.entrada, || match &l.formato {
            Formato::F32(w) => Origem::F32(w.clone()),
            Formato::Bf16(w) => Origem::Bf16(w.to_vec()),
            Formato::Int { .. } | Formato::Q8 { .. } | Formato::Q6 { .. } => {
                let mut tudo = vec![0.0f32; l.saida * l.entrada];
                for (o, linha) in tudo.chunks_mut(l.entrada).enumerate() {
                    l.linha(o, linha);
                }
                Origem::F32(tudo)
            }
        })
    }

    /// Modo de PERFIL do gemv (só para investigação): as etapas são sincronizadas uma a uma para medir cada
    /// uma — subir x, alocar z, kernel, baixar z. Mais lento que o normal (4 sincronizações em vez de 1).
    fn gemv_medido(&self, w: PesoGpu, x: &[f32], entrada: usize, saida: usize) -> Result<Vec<f32>> {
        use std::time::Instant;
        let genericos = vec![entrada.to_string()];
        let t0 = Instant::now();
        let xd: Arc<Tensor<f32>> = api::copy_host_vec_to_device(&Arc::new(x.to_vec())).sync().map_err(erro)?.into();
        let t1 = Instant::now();
        let z = api::zeros::<f32>(&[saida]).sync().map_err(erro)?.partition([GV_BM]);
        let t2 = Instant::now();
        let z = match w {
            PesoGpu::F32(w) => kernels::gemv(z, w, xd).generics(genericos).sync().map_err(erro)?.0,
            PesoGpu::Bf16(w) => kernels::gemv_bf16(z, w, xd).generics(genericos).sync().map_err(erro)?.0,
        };
        let t3 = Instant::now();
        let y = z.unpartition().to_host_vec().sync().map_err(erro)?;
        let t4 = Instant::now();
        let ms = |a: Instant, b: Instant| (b - a).as_secs_f64() * 1000.0;
        let mut g = TEMPOS.lock().unwrap();
        let e = g.get_or_insert_with(HashMap::new).entry((entrada, saida)).or_insert([0.0; 5]);
        e[0] += 1.0;
        e[1] += ms(t0, t1);
        e[2] += ms(t1, t2);
        e[3] += ms(t2, t3);
        e[4] += ms(t3, t4);
        Ok(y)
    }

    /// y = x·Wᵀ com W residente. 1 token: `gemv`. Vários: `gemm` como (W·xᵀ)ᵀ.
    /// Tudo encadeado numa sincronização só: subir x, alocar z, kernel, baixar z.
    fn produto(&self, w: PesoGpu, x: &[f32], t: usize, entrada: usize, saida: usize) -> Result<Vec<f32>> {
        if t == 1 && entrada % GV_BK == 0 && saida % GV_BM == 0 && perfil_ligado() {
            return self.gemv_medido(w, x, entrada, saida);
        }
        if t == 1 && entrada % GV_BK == 0 && saida % GV_BM == 0 {
            let genericos = vec![entrada.to_string()];
            let z = api::zeros::<f32>(&[saida]).partition([GV_BM]);
            let xd = api::copy_host_vec_to_device(&Arc::new(x.to_vec()));
            return match w {
                PesoGpu::F32(w) => kernels::gemv(z, w, xd).generics(genericos).first().unpartition().to_host_vec().sync(),
                PesoGpu::Bf16(w) => kernels::gemv_bf16(z, w, xd).generics(genericos).first().unpartition().to_host_vec().sync(),
            }
            .map_err(erro);
        }
        let mp = t.div_ceil(BN) * BN; // colunas de xᵀ, completadas com zero até múltiplo de 16
        let mut xt = vec![0.0f32; entrada * mp];
        for ti in 0..t {
            for k in 0..entrada {
                xt[k * mp + ti] = x[ti * entrada + k];
            }
        }
        let xd = api::copy_host_vec_to_device(&Arc::new(xt)).reshape(&[entrada, mp]);
        let z = api::zeros::<f32>(&[saida, mp]).partition([BM, BN]);
        let zt: Vec<f32> = match w {
            PesoGpu::F32(w) => {
                let g = vec!["f32".to_string(), BM.to_string(), BN.to_string(), BK.to_string(), entrada.to_string()];
                kernels::gemm(z, w, xd).generics(g).first().unpartition().to_host_vec().sync()
            }
            PesoGpu::Bf16(w) => kernels::gemm_bf16(z, w, xd).generics(vec![entrada.to_string()]).first().unpartition().to_host_vec().sync(),
        }
        .map_err(erro)?; // [saida, mp]
        let mut y = vec![0.0f32; t * saida];
        for o in 0..saida {
            for ti in 0..t {
                y[ti * saida + o] = zt[o * mp + ti];
            }
        }
        Ok(y)
    }

    /// Várias lineares com a mesma entrada empilhadas numa matriz só `[saida_1 + saida_2 + …, entrada]`,
    /// residente. Todas bf16 ⇒ a fundida fica bf16; senão sobe em f32 (inteiros desquantizados).
    pub(crate) fn peso_fundido(&self, ls: &[&Linear]) -> Result<PesoGpu> {
        let entrada = ls[0].entrada;
        let total: usize = ls.iter().map(|l| l.saida).sum();
        let todas_bf16 = ls.iter().all(|l| matches!(l.formato, Formato::Bf16(_)));
        // chave do grupo: os endereços das partes; impressão digital: a das partes, misturadas
        let mut chave = 0xcbf2_9ce4_8422_2325usize;
        let mut d = [0u64; 17];
        for l in ls {
            let b = bytes_de(l);
            chave = (chave ^ b.as_ptr() as usize).wrapping_mul(0x100_0000_01b3);
            for (a, v) in d.iter_mut().zip(Digital::de(b).0) {
                *a = a.rotate_left(7) ^ v;
            }
        }
        self.residente(chave, Digital(d), total, entrada, || {
            if todas_bf16 {
                let mut tudo = Vec::with_capacity(total * entrada);
                for l in ls {
                    let Formato::Bf16(w) = &l.formato else { unreachable!() };
                    tudo.extend_from_slice(w);
                }
                Origem::Bf16(tudo)
            } else {
                let mut tudo = vec![0.0f32; total * entrada];
                let mut o0 = 0;
                for l in ls {
                    for o in 0..l.saida {
                        l.linha(o, &mut tudo[(o0 + o) * entrada..(o0 + o + 1) * entrada]);
                    }
                    o0 += l.saida;
                }
                Origem::F32(tudo)
            }
        })
    }

    /// Um vetor f32 (peso de norma, por exemplo) residente na placa — mesmo cache das matrizes.
    pub(crate) fn vetor_residente(&self, v: &[f32]) -> Result<Arc<Tensor<f32>>> {
        let b = como_bytes(v);
        match self.residente(b.as_ptr() as usize, Digital::de(b), 1, v.len(), || Origem::F32(v.to_vec()))? {
            PesoGpu::F32(t) => Ok(t),
            PesoGpu::Bf16(_) => unreachable!("vetor sobe em f32"),
        }
    }

    /// O kernel exige saída múltipla de 16 e entrada múltipla de 8; fora disso, CPU.
    fn cabe(entrada: usize, saida: usize) -> bool {
        saida % BM == 0 && entrada % BK == 0
    }
}

impl Calculo for Gpu {
    fn gpu(&self) -> Option<&Gpu> {
        Some(self)
    }

    fn linear(&self, x: &[f32], t: usize, l: &Linear) -> Vec<f32> {
        if !Self::cabe(l.entrada, l.saida) {
            return crate::comum::Cpu.linear(x, t, l);
        }
        let mut xs = x.to_vec();
        srq(&mut xs, l.srq_entrada);
        let mut y = self.peso_de(l).and_then(|w| self.produto(w, &xs, t, l.entrada, l.saida)).expect("linear na GPU");
        srq(&mut y, l.srq_saida);
        y
    }

    fn lineares(&self, x: &[f32], t: usize, ls: &[&Linear]) -> Vec<Vec<f32>> {
        // Funde quando a conta não muda: mesma entrada e a MESMA escala de SRQ na entrada (então a entrada
        // arredondada é idêntica para todas). A saída de cada parte é arredondada depois, com a escala dela.
        // Todas bf16 ⇒ a fundida fica bf16; senão sobe em f32 (inteiros desquantizados).
        let fundivel = ls.len() > 1
            && ls.iter().all(|l| l.entrada == ls[0].entrada && l.srq_entrada == ls[0].srq_entrada)
            && Self::cabe(ls[0].entrada, ls.iter().map(|l| l.saida).sum());
        if !fundivel {
            return ls.iter().map(|l| self.linear(x, t, l)).collect();
        }
        let entrada = ls[0].entrada;
        let total: usize = ls.iter().map(|l| l.saida).sum();
        let mut xs = x.to_vec();
        srq(&mut xs, ls[0].srq_entrada);
        let fundida = self.peso_fundido(ls).and_then(|w| self.produto(w, &xs, t, entrada, total)).expect("lineares na GPU");
        // corta [t, total] de volta em cada parte
        let mut saidas: Vec<Vec<f32>> = ls.iter().map(|l| Vec::with_capacity(t * l.saida)).collect();
        for ti in 0..t {
            let mut ini = ti * total;
            for (s, l) in saidas.iter_mut().zip(ls) {
                s.extend_from_slice(&fundida[ini..ini + l.saida]);
                ini += l.saida;
            }
        }
        for (s, l) in saidas.iter_mut().zip(ls) {
            srq(s, l.srq_saida);
        }
        saidas
    }

    fn matriz(&self, x: &[f32], t: usize, w: &[f32], entrada: usize, saida: usize) -> Vec<f32> {
        if !Self::cabe(entrada, saida) {
            return ops::linear(x, t, w, entrada, saida);
        }
        let b = como_bytes(w);
        self.residente(b.as_ptr() as usize, Digital::de(b), saida, entrada, || Origem::F32(w.to_vec()))
            .and_then(|wd| self.produto(wd, x, t, entrada, saida))
            .expect("matriz na GPU")
    }
}
