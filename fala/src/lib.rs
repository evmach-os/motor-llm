//! Fala → texto local com o whisper.cpp (MIT), só na CPU. Recebe um trecho curto que alguém já separou como fala
//! (quem chama tem o detector) e devolve o texto com a confiança; [`motivo_para_descartar`] derruba o que o Whisper
//! costuma inventar no silêncio e no ruído.

use std::ffi::{CStr, CString, c_char, c_float, c_int, c_void};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

mod filtro;
pub use filtro::motivo_para_descartar;

/// A taxa que o Whisper espera.
pub const TAXA: u32 = 16_000;
/// Um trecho por vez cabe na janela de 30 s do modelo (com folga).
pub const MAX_SEGUNDOS: usize = 29;

#[repr(C)]
#[derive(Default)]
struct Bruto {
    confianca: c_float,
    sem_fala: c_float,
    idioma: c_int,
}

unsafe extern "C" {
    fn fala_abrir(caminho: *const c_char) -> *mut c_void;
    fn fala_fechar(ctx: *mut c_void);
    fn fala_idioma(nome: *const c_char) -> c_int;
    fn fala_nome_idioma(id: c_int) -> *const c_char;
    fn fala_transcrever(
        ctx: *mut c_void,
        amostras: *const c_float,
        n: c_int,
        idioma: *const c_char,
        vocabulario: *const c_char,
        threads: c_int,
        contexto_audio: c_int,
        cancelada: extern "C" fn(*mut c_void) -> bool,
        dados: *mut c_void,
        texto: *mut c_char,
        capacidade: c_int,
        r: *mut Bruto,
    ) -> c_int;
}

#[derive(Clone, Debug, PartialEq)]
pub struct Transcricao {
    pub texto: String,
    /// média da probabilidade dos tokens (0 a 1)
    pub confianca: f32,
    /// probabilidade de o trecho não ter fala, segundo o Whisper (0 a 1)
    pub sem_fala: f32,
    /// código do idioma (o pedido, ou o detectado)
    pub idioma: String,
}

/// Um modelo carregado na RAM. Uma transcrição por vez (`&mut`).
pub struct Modelo {
    ctx: *mut c_void,
}

// SAFETY: o contexto do whisper.cpp não é preso a uma thread; o `&mut` garante um uso por vez.
unsafe impl Send for Modelo {}

impl Drop for Modelo {
    fn drop(&mut self) {
        // SAFETY: ponteiro de `fala_abrir`, liberado uma vez.
        unsafe { fala_fechar(self.ctx) };
    }
}

extern "C" fn conferir(dados: *mut c_void) -> bool {
    // SAFETY: `dados` é o `AtomicBool` de `transcrever`, vivo durante a chamada.
    unsafe { &*dados.cast::<AtomicBool>() }.load(Ordering::Relaxed)
}

/// O idioma existe no Whisper (`pt`, `en`…) ou é `auto`?
pub fn idioma_valido(idioma: &str) -> bool {
    // SAFETY: string C válida durante a chamada.
    idioma == "auto" || CString::new(idioma).is_ok_and(|c| unsafe { fala_idioma(c.as_ptr()) } >= 0)
}

/// Esta CPU roda o motor de fala?
pub fn cpu_serve() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") && is_x86_feature_detected!("f16c")
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        false
    }
}

impl Modelo {
    /// Abre um `ggml-*.bin`. Confira o hash antes: o ggml encerra o processo com um arquivo corrompido.
    pub fn abrir(caminho: &Path) -> Result<Self, String> {
        if !cpu_serve() {
            return Err("a transcrição de fala precisa de um processador com AVX2".into());
        }
        let c = CString::new(caminho.to_string_lossy().as_bytes()).map_err(|_| "caminho do modelo inválido")?;
        // SAFETY: string C válida; o ponteiro devolvido é nosso até o Drop.
        let ctx = unsafe { fala_abrir(c.as_ptr()) };
        if ctx.is_null() { Err(format!("não deu para abrir o modelo de fala {}", caminho.display())) } else { Ok(Self { ctx }) }
    }

    /// `amostras`: mono, 16 kHz, −1 a 1. `vocabulario`: nomes e palavras prováveis (ajuda o Whisper a escrevê-los
    /// certo). `cancelada` interrompe no meio.
    pub fn transcrever(&mut self, amostras: &[f32], idioma: &str, vocabulario: &str, threads: usize, cancelada: &AtomicBool) -> Result<Transcricao, String> {
        if amostras.len() > MAX_SEGUNDOS * TAXA as usize {
            return Err(format!("trecho longo demais: até {MAX_SEGUNDOS} s"));
        }
        if !idioma_valido(idioma) {
            return Err(format!("idioma desconhecido: {idioma}"));
        }
        // o Whisper recusa menos de 100 ms e erra palavras coladas na borda: 200 ms de silêncio de cada lado
        let borda = TAXA as usize / 5;
        let mut x = vec![0f32; borda];
        x.extend_from_slice(amostras);
        x.resize((x.len() + borda).max(TAXA as usize * 11 / 10), 0.0);
        // o codificador sempre processa 30 s (1500 posições); num trecho curto, só a parte usada, com folga
        let contexto = (x.len() * 1500 / (30 * TAXA as usize) + CONTEXTO_FOLGA).clamp(CONTEXTO_MINIMO, 1500);
        let (idioma, vocabulario) = (CString::new(idioma).unwrap(), CString::new(vocabulario.replace('\0', " ")).unwrap());
        let mut texto = vec![0u8; 8 << 10];
        let mut bruto = Bruto::default();
        // SAFETY: todos os ponteiros valem durante a chamada (síncrona); `texto` tem a capacidade dita.
        let r = unsafe {
            fala_transcrever(
                self.ctx,
                x.as_ptr(),
                x.len() as c_int,
                idioma.as_ptr(),
                vocabulario.as_ptr(),
                threads.max(1) as c_int,
                contexto as c_int,
                conferir,
                std::ptr::from_ref(cancelada).cast_mut().cast(),
                texto.as_mut_ptr().cast(),
                texto.len() as c_int,
                &mut bruto,
            )
        };
        match r {
            0 => {}
            _ if cancelada.load(Ordering::Relaxed) => return Err("cancelada".into()),
            _ => return Err("o Whisper não conseguiu transcrever o trecho".into()),
        }
        let texto = CStr::from_bytes_until_nul(&texto).map_err(|e| e.to_string())?.to_string_lossy().trim().to_string();
        // SAFETY: devolve uma string estática do whisper.cpp (ou nulo com id inválido).
        let nome = unsafe { fala_nome_idioma(bruto.idioma) };
        let idioma = if nome.is_null() { String::new() } else { unsafe { CStr::from_ptr(nome) }.to_string_lossy().into_owned() };
        Ok(Transcricao { texto, confianca: bruto.confianca, sem_fala: bruto.sem_fala, idioma })
    }
}

/// Folga (posições de 20 ms) além do áudio, e o mínimo: abaixo disso o Whisper começa a repetir palavras.
const CONTEXTO_FOLGA: usize = 128;
const CONTEXTO_MINIMO: usize = 512;
