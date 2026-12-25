//! O Media Foundation do Windows. As bibliotecas são abertas na hora do uso: nas edições N, que vêm sem elas, só o vídeo deixa de
//! funcionar, e o motor abre normalmente.

use super::{Cadencia, Entrega, Informacoes, MAX_TRECHO_S, Som, Trecho, caber, conferir_resolucao, girar, preparar_som};
use std::ffi::c_void;
use std::path::Path;
use std::sync::OnceLock;
use std::sync::mpsc::SyncSender;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::core::{GUID, HRESULT, Interface, PCSTR, PCWSTR, w};

const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
const AUDIO: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
const TUDO: u32 = MF_SOURCE_READER_ALL_STREAMS.0 as u32;
const ARQUIVO: u32 = MF_SOURCE_READER_MEDIASOURCE.0 as u32;
/// O Media Foundation conta o tempo em unidades de 100 ns.
const UNIDADES: f64 = 1e7;

type Criar = unsafe extern "system" fn(*mut *mut c_void) -> HRESULT;

/// As funções que usamos, achadas uma vez.
struct Funcoes {
    iniciar: unsafe extern "system" fn(u32, u32) -> HRESULT,
    encerrar: unsafe extern "system" fn() -> HRESULT,
    atributos: unsafe extern "system" fn(*mut *mut c_void, u32) -> HRESULT,
    tipo: Criar,
    amostra: Criar,
    memoria: unsafe extern "system" fn(u32, *mut *mut c_void) -> HRESULT,
    arquivo: unsafe extern "system" fn(i32, i32, i32, PCWSTR, *mut *mut c_void) -> HRESULT,
    leitor: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT,
    escritor: unsafe extern "system" fn(PCWSTR, *mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT,
}

// o tipo de destino de cada `transmute` é o do campo que o recebe
#[allow(clippy::missing_transmute_annotations)]
fn funcoes() -> Result<&'static Funcoes, String> {
    static F: OnceLock<Option<Funcoes>> = OnceLock::new();
    F.get_or_init(|| {
        // SAFETY: nomes fixos de bibliotecas do System32; cada endereço vira o tipo que a documentação dá para a função.
        unsafe {
            let plat = LoadLibraryExW(w!("mfplat.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
            let rw = LoadLibraryExW(w!("mfreadwrite.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
            macro_rules! achar {
                ($dll:expr, $nome:literal) => {
                    std::mem::transmute(GetProcAddress($dll, PCSTR(concat!($nome, "\0").as_ptr()))?)
                };
            }
            Some(Funcoes {
                iniciar: achar!(plat, "MFStartup"),
                encerrar: achar!(plat, "MFShutdown"),
                atributos: achar!(plat, "MFCreateAttributes"),
                tipo: achar!(plat, "MFCreateMediaType"),
                amostra: achar!(plat, "MFCreateSample"),
                memoria: achar!(plat, "MFCreateMemoryBuffer"),
                arquivo: achar!(plat, "MFCreateFile"),
                leitor: achar!(rw, "MFCreateSourceReaderFromByteStream"),
                escritor: achar!(rw, "MFCreateSinkWriterFromURL"),
            })
        }
    })
    .as_ref()
    .ok_or_else(|| "este Windows não tem os recursos de vídeo: instale o Media Feature Pack (Configurações > Recursos opcionais)".into())
}

/// O Windows em uma frase que a pessoa entende.
fn erro(o_que: &str, e: &windows::core::Error) -> String {
    match e.code() {
        MF_E_TOPO_CODEC_NOT_FOUND | MF_E_INVALIDMEDIATYPE | MF_E_UNSUPPORTED_BYTESTREAM_TYPE | MF_E_UNSUPPORTED_FORMAT => {
            format!("{o_que}: o Windows não tem o decodificador deste vídeo. Converta para MP4 (H.264), ou instale na Microsoft Store a extensão do formato (HEVC, AV1 ou VP9)")
        }
        c => format!("{o_que}: {} ({:#010x})", e.message(), c.0),
    }
}

fn criar<T: Interface>(o_que: &str, f: impl FnOnce(*mut *mut c_void) -> HRESULT) -> Result<T, String> {
    let mut p = std::ptr::null_mut();
    f(&mut p).ok().map_err(|e| erro(o_que, &e))?;
    if p.is_null() {
        return Err(format!("{o_que}: o Windows não respondeu"));
    }
    // SAFETY: a função devolveu sucesso e um ponteiro da interface pedida, com uma referência que passa a ser nossa.
    Ok(unsafe { T::from_raw(p) })
}

/// O Media Foundation ligado nesta linha de execução; o último a sair apaga a luz. Precisa sair DEPOIS dos objetos dele.
struct Ligado {
    f: &'static Funcoes,
    com: bool,
}

impl Ligado {
    fn novo() -> Result<Self, String> {
        let f = funcoes()?;
        // SAFETY: cada chamada que deu certo tem o par no Drop.
        unsafe {
            // outro modo já escolhido nesta linha também serve: só não é nosso para encerrar
            let com = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
            let r = (f.iniciar)(MF_VERSION, MFSTARTUP_LITE);
            if let Err(e) = r.ok() {
                if com {
                    CoUninitialize();
                }
                return Err(erro("os recursos de vídeo do Windows não abriram", &e));
            }
            Ok(Self { f, com })
        }
    }

    fn atributos(&self) -> Result<IMFAttributes, String> {
        // SAFETY: o ponteiro de saída é válido durante a chamada.
        criar("vídeo", |p| unsafe { (self.f.atributos)(p, 4) })
    }

    fn tipo(&self, maior: &GUID, menor: &GUID) -> Result<IMFMediaType, String> {
        // SAFETY: idem; os GUIDs são estáticos.
        unsafe {
            let t: IMFMediaType = criar("vídeo", |p| (self.f.tipo)(p))?;
            t.SetGUID(&MF_MT_MAJOR_TYPE, maior).and_then(|()| t.SetGUID(&MF_MT_SUBTYPE, menor)).map_err(|e| erro("vídeo", &e))?;
            Ok(t)
        }
    }

    fn leitor(&self, caminho: &Path) -> Result<IMFSourceReader, String> {
        let nome = largo(caminho);
        // SAFETY: `nome` termina em zero e vive até o fim; as interfaces são válidas.
        unsafe {
            // o arquivo entra como bytes: o Windows não procura nada pelo endereço dele
            let bytes: IMFByteStream = criar("não deu para abrir o vídeo", |p| {
                (self.f.arquivo)(MF_ACCESSMODE_READ.0, MF_OPENMODE_FAIL_IF_NOT_EXIST.0, MF_FILEFLAGS_NONE.0, PCWSTR(nome.as_ptr()), p)
            })?;
            let a = self.atributos()?;
            // cores convertidas para RGB e nada de placa de vídeo: ela é dos modelos
            a.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)
                .and_then(|()| a.SetUINT32(&MF_SOURCE_READER_DISABLE_DXVA, 1))
                .map_err(|e| erro("vídeo", &e))?;
            let r: IMFSourceReader = criar("não deu para abrir o vídeo", |p| (self.f.leitor)(bytes.as_raw(), a.as_raw(), p))?;
            r.SetStreamSelection(TUDO, false).map_err(|e| erro("não deu para abrir o vídeo", &e))?;
            Ok(r)
        }
    }

    fn amostra(&self, bytes: &[u8], inicio: i64, duracao: i64) -> Result<IMFSample, String> {
        let falha = |e: windows::core::Error| erro("não deu para gravar o vídeo", &e);
        let n = u32::try_from(bytes.len()).map_err(|_| "quadro grande demais".to_string())?;
        // SAFETY: a memória pedida tem `n` bytes, e a cópia fica entre Lock e Unlock.
        unsafe {
            let m: IMFMediaBuffer = criar("não deu para gravar o vídeo", |p| (self.f.memoria)(n, p))?;
            let mut destino = std::ptr::null_mut();
            m.Lock(&mut destino, None, None).map_err(falha)?;
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), destino, bytes.len());
            m.Unlock().and_then(|()| m.SetCurrentLength(n)).map_err(falha)?;
            let a: IMFSample = criar("não deu para gravar o vídeo", |p| (self.f.amostra)(p))?;
            a.AddBuffer(&m).and_then(|()| a.SetSampleTime(inicio)).and_then(|()| a.SetSampleDuration(duracao)).map_err(falha)?;
            Ok(a)
        }
    }
}

impl Drop for Ligado {
    fn drop(&mut self) {
        // SAFETY: o par do que `novo` ligou.
        unsafe {
            let _ = (self.f.encerrar)();
            if self.com {
                CoUninitialize();
            }
        }
    }
}

fn largo(p: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    p.as_os_str().encode_wide().chain([0]).collect()
}

/// Dois números num só, como o Media Foundation guarda tamanho e fração.
fn par(a: u32, b: u32) -> u64 {
    u64::from(a) << 32 | u64::from(b)
}
fn abrir_par(x: u64) -> (u32, u32) {
    ((x >> 32) as u32, x as u32)
}

/// O que o arquivo diz de si, sem decodificar nada. Devolve também a rotação.
fn descrever(r: &IMFSourceReader) -> Result<(Informacoes, u32), String> {
    // SAFETY: `r` é válido, e cada leitura devolve um valor nosso.
    unsafe {
        let t = r.GetNativeMediaType(VIDEO, 0).map_err(|_| "este arquivo não tem vídeo".to_string())?;
        let (l, a) = t.GetUINT64(&MF_MT_FRAME_SIZE).map(abrir_par).map_err(|e| erro("não deu para ler o tamanho do vídeo", &e))?;
        conferir_resolucao(l, a)?;
        let (n, d) = t.GetUINT64(&MF_MT_FRAME_RATE).map(abrir_par).unwrap_or((30, 1));
        let fps = if d == 0 || n == 0 { 30.0 } else { f64::from(n) / f64::from(d) };
        let duracao = r.GetPresentationAttribute(ARQUIVO, &MF_PD_DURATION).ok().and_then(|v| u64::try_from(&v).ok()).unwrap_or(0) as f64 / UNIDADES;
        let rotacao = t.GetUINT32(&MF_MT_VIDEO_ROTATION).unwrap_or(0) % 360;
        let (largura, altura) = if matches!(rotacao, 90 | 270) { (a, l) } else { (l, a) };
        let tem_som = r.GetNativeMediaType(AUDIO, 0).is_ok();
        Ok((Informacoes { duracao_s: duracao, largura, altura, fps: fps.clamp(1.0, 240.0), tem_som }, rotacao))
    }
}

pub(super) fn ver(caminho: &Path) -> Result<Informacoes, String> {
    let mf = Ligado::novo()?;
    let r = mf.leitor(caminho)?;
    descrever(&r).map(|(i, _)| i)
}

fn ir_para(r: &IMFSourceReader, s: f64) -> Result<(), String> {
    if s <= 0.0 {
        return Ok(());
    }
    // SAFETY: a posição é um número inteiro de unidades, como o formato padrão (GUID zerado) pede.
    unsafe { r.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from((s * UNIDADES) as i64)).map_err(|e| erro("não deu para ir até o começo do trecho", &e)) }
}

/// Onde o trecho acaba, com os limites conferidos.
fn fim_do_trecho(i: &Informacoes, inicio_s: f64, duracao_s: f64) -> Result<f64, String> {
    // sem a duração no arquivo (gravação interrompida), o fim é o pedido
    let fim_do_arquivo = if i.duracao_s > 0.0 { i.duracao_s } else { f64::INFINITY };
    if inicio_s >= fim_do_arquivo {
        return Err(format!("o trecho começa em {inicio_s:.1} s, mas o vídeo tem {:.1} s", i.duracao_s));
    }
    let fim = if duracao_s > 0.0 { (inicio_s + duracao_s).min(fim_do_arquivo) } else { fim_do_arquivo };
    if !fim.is_finite() {
        return Err("o arquivo não diz quanto dura: informe a duração do trecho".into());
    }
    if fim - inicio_s > MAX_TRECHO_S {
        return Err(format!("o trecho tem {:.0} s; o máximo é {MAX_TRECHO_S:.0} s", fim - inicio_s));
    }
    Ok(fim)
}

/// Como os pontos estão na memória do decodificador.
struct Formato {
    largura: u32,
    altura: u32,
    /// bytes de uma linha para a de baixo; negativo = de baixo para cima
    passo: i32,
    /// a parte que se vê: x, y, largura, altura
    visivel: (u32, u32, u32, u32),
    /// a largura de cada ponto em relação à altura
    ponto: f64,
}

fn formato(r: &IMFSourceReader) -> Result<Formato, String> {
    // SAFETY: `r` é válido; a área é lida para uma estrutura do tamanho que o Windows declara.
    unsafe {
        let t = r.GetCurrentMediaType(VIDEO).map_err(|e| erro("não deu para ler o vídeo", &e))?;
        let (largura, altura) = t.GetUINT64(&MF_MT_FRAME_SIZE).map(abrir_par).map_err(|e| erro("não deu para ler o vídeo", &e))?;
        conferir_resolucao(largura, altura)?;
        let passo = t.GetUINT32(&MF_MT_DEFAULT_STRIDE).map_or(largura as i32 * 4, |p| p as i32);
        let mut area = [0u8; size_of::<MFVideoArea>()];
        let lida = t.GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, &mut area, None).is_ok();
        let a: MFVideoArea = std::ptr::read_unaligned(area.as_ptr().cast());
        let (x, y) = (a.OffsetX.value.max(0) as u32, a.OffsetY.value.max(0) as u32);
        let (l, h) = (a.Area.cx.max(0) as u32, a.Area.cy.max(0) as u32);
        let serve = lida && l > 0 && h > 0 && x.checked_add(l).is_some_and(|f| f <= largura) && y.checked_add(h).is_some_and(|f| f <= altura);
        let (n, d) = t.GetUINT64(&MF_MT_PIXEL_ASPECT_RATIO).map(abrir_par).unwrap_or((1, 1));
        let ponto = if n == 0 || d == 0 { 1.0 } else { (f64::from(n) / f64::from(d)).clamp(0.25, 4.0) };
        Ok(Formato { largura, altura, passo, visivel: if serve { (x, y, l, h) } else { (0, 0, largura, altura) }, ponto })
    }
}

/// Copia a parte visível, de BGRX para RGB. `None` = a memória é menor do que o formato diz.
fn copiar(bytes: &[u8], primeira: usize, passo: isize, f: &Formato) -> Option<image::RgbImage> {
    let (x, y, l, a) = f.visivel;
    let mut rgb = Vec::with_capacity(l as usize * a as usize * 3);
    for i in y..y + a {
        let linha = primeira.checked_add_signed(passo.checked_mul(i as isize)?)?.checked_add(x as usize * 4)?;
        for p in bytes.get(linha..linha.checked_add(l as usize * 4)?)?.as_chunks::<4>().0 {
            rgb.extend([p[2], p[1], p[0]]);
        }
    }
    image::RgbImage::from_raw(l, a, rgb)
}

fn pontos(s: &IMFSample, f: &Formato) -> Result<image::RgbImage, String> {
    let falha = |e: windows::core::Error| erro("não deu para ler um quadro", &e);
    // SAFETY: a memória só é lida entre Lock e Unlock, e dentro do tamanho que o Windows declara.
    unsafe {
        let m = s.ConvertToContiguousBuffer().map_err(falha)?;
        let r = if let Ok(m2) = m.cast::<IMF2DBuffer2>() {
            let (mut linha, mut passo, mut inicio, mut n) = (std::ptr::null_mut(), 0i32, std::ptr::null_mut(), 0u32);
            m2.Lock2DSize(MF2DBuffer_LockFlags_Read, &mut linha, &mut passo, &mut inicio, &mut n).map_err(falha)?;
            let r = (linha as usize)
                .checked_sub(inicio as usize)
                .and_then(|primeira| copiar(std::slice::from_raw_parts(inicio, n as usize), primeira, passo as isize, f));
            let _ = m2.Unlock2D();
            r
        } else {
            let (mut inicio, mut n) = (std::ptr::null_mut(), 0u32);
            m.Lock(&mut inicio, None, Some(&mut n)).map_err(falha)?;
            let passo = f.passo as isize;
            let primeira = if passo < 0 { passo.unsigned_abs() * (f.altura as usize - 1) } else { 0 };
            let r = copiar(std::slice::from_raw_parts(inicio, n as usize), primeira, passo, f);
            let _ = m.Unlock();
            r
        };
        r.ok_or_else(|| format!("um quadro do vídeo veio incompleto ({}×{})", f.largura, f.altura))
    }
}

/// Um passo da leitura: a amostra e o instante dela em segundos. `Ok(None)` = acabou.
fn proxima(r: &IMFSourceReader, qual: u32, mudou: &mut bool) -> Result<Option<(IMFSample, f64)>, String> {
    // um arquivo malformado pode responder "nada ainda" para sempre
    for _ in 0..10_000 {
        let (mut sinais, mut pts, mut s) = (0u32, 0i64, None);
        // SAFETY: os ponteiros de saída vivem durante a chamada.
        unsafe { r.ReadSample(qual, 0, None, Some(&mut sinais), Some(&mut pts), Some(&mut s)) }.map_err(|e| erro("não deu para ler o vídeo", &e))?;
        let tem = |f: MF_SOURCE_READER_FLAG| sinais & f.0 as u32 != 0;
        if tem(MF_SOURCE_READERF_ERROR) {
            return Err("o vídeo tem um erro no meio e não dá para continuar".into());
        }
        *mudou |= tem(MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED);
        if let Some(s) = s {
            return Ok(Some((s, pts as f64 / UNIDADES)));
        }
        if tem(MF_SOURCE_READERF_ENDOFSTREAM) {
            return Ok(None);
        }
    }
    Err("o vídeo não entrega quadros: o arquivo pode estar corrompido".into())
}

pub(super) fn ler_trecho(t: &Trecho, abriu: &SyncSender<Result<(Informacoes, u64), String>>, saida: &SyncSender<Entrega>) {
    let preparar = || {
        let mf = Ligado::novo()?;
        let r = mf.leitor(&t.caminho)?;
        let (info, rotacao) = descrever(&r)?;
        let fim = fim_do_trecho(&info, t.inicio_s, t.duracao_s)?;
        let fps = if t.fps == 0 { info.fps } else { f64::from(t.fps) };
        let tipo = mf.tipo(&MFMediaType_Video, &MFVideoFormat_RGB32)?;
        // SAFETY: interfaces válidas.
        unsafe { r.SetCurrentMediaType(VIDEO, None, &tipo).and_then(|()| r.SetStreamSelection(VIDEO, true)) }.map_err(|e| erro("não deu para ler o vídeo", &e))?;
        // um MP4 com quadros B começa um ou dois quadros depois do zero, e sem esse desconto o último se perderia. Um atraso
        // maior é do próprio vídeo
        let (primeira, em) = proxima(&r, VIDEO, &mut false)?.ok_or("o vídeo não tem nenhum quadro")?;
        let atraso = if (0.0..=4.5 / info.fps).contains(&em) { em } else { 0.0 };
        let primeira = if t.inicio_s > 0.0 { None } else { Some(primeira) };
        if primeira.is_none() {
            ir_para(&r, t.inicio_s + atraso)?;
        }
        Ok((mf, r, info, rotacao, Cadencia::nova(t.inicio_s, fim, fps), primeira, atraso))
    };
    // o que é declarado por último sai primeiro: o leitor precisa sair antes do Media Foundation
    let (_mf, r, info, rotacao, cadencia, primeira, atraso) = match preparar() {
        Ok(x) => x,
        Err(e) => {
            let _ = abriu.send(Err(e));
            return;
        }
    };
    if abriu.send(Ok((info, cadencia.total))).is_err() {
        return;
    }
    if let Err(e) = quadros(&r, rotacao, cadencia, (primeira, atraso), t.lado_max, saida) {
        let _ = saida.send(Err(e));
    }
}

/// Lê, escolhe e entrega. Um quadro só é convertido se algum instante de saída o usa. `primeira`: a amostra já lida, quando o
/// trecho começa no zero; `atraso`: quanto descontar do instante de todas.
fn quadros(r: &IMFSourceReader, rotacao: u32, mut c: Cadencia, (primeira, atraso): (Option<IMFSample>, f64), lado_max: u32, saida: &SyncSender<Entrega>) -> Result<(), String> {
    // o formato pode ter mudado na amostra já lida
    let mut mudou = true;
    let mut f = formato(r)?;
    let mut atual = match primeira {
        Some(s) => s,
        None => proxima(r, VIDEO, &mut mudou)?.ok_or("o trecho pedido não tem nenhum quadro")?.0,
    };
    // todos os quadros saem com o tamanho do primeiro
    let mut tamanho = None;
    while !c.acabou() {
        if std::mem::take(&mut mudou) {
            f = formato(r)?;
        }
        let f_do_atual = Formato { ..f };
        let seguinte = proxima(r, VIDEO, &mut mudou)?;
        let n = c.antes_de(seguinte.as_ref().map(|x| x.1 - atraso));
        if n > 0 {
            let img = pontos(&atual, &f_do_atual)?;
            // pontos que não são quadrados: estica antes de girar
            let largura = (f64::from(img.width()) * f_do_atual.ponto).round().max(1.0) as u32;
            let (l, a) = if matches!(rotacao, 90 | 270) { (img.height(), largura) } else { (largura, img.height()) };
            let (l, a) = *tamanho.get_or_insert_with(|| caber(l, a, lado_max));
            let img = girar(img, rotacao);
            let img = if img.dimensions() == (l, a) { img } else { image::imageops::resize(&img, l, a, image::imageops::FilterType::Triangle) };
            let rgb = img.into_raw();
            for _ in 0..n {
                let q = super::Quadro { largura: l, altura: a, rgb: rgb.clone(), t_s: c.instante() };
                c.feitos += 1;
                if saida.send(Ok(q)).is_err() {
                    return Ok(()); // quem lia desistiu
                }
            }
        }
        match seguinte {
            Some((s, _)) => atual = s,
            None => break,
        }
    }
    Ok(())
}

pub(super) fn ler_som(caminho: &Path, inicio_s: f64, duracao_s: f64) -> Result<Option<Som>, String> {
    let falha = |e: windows::core::Error| erro("não deu para ler o som do vídeo", &e);
    let mf = Ligado::novo()?;
    let r = mf.leitor(caminho)?;
    let (info, _) = descrever(&r)?;
    if !info.tem_som {
        return Ok(None);
    }
    let fim = fim_do_trecho(&info, inicio_s, duracao_s)?;
    let tipo = mf.tipo(&MFMediaType_Audio, &MFAudioFormat_PCM)?;
    // SAFETY: interfaces válidas; a memória do som só é lida entre Lock e Unlock.
    unsafe {
        tipo.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16).map_err(falha)?;
        r.SetCurrentMediaType(AUDIO, None, &tipo).and_then(|()| r.SetStreamSelection(AUDIO, true)).map_err(falha)?;
        let t = r.GetCurrentMediaType(AUDIO).map_err(falha)?;
        let taxa = t.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND).map_err(falha)?;
        let canais = t.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS).map_err(falha)?;
        if !(8_000..=192_000).contains(&taxa) || !(1..=8).contains(&canais) || t.GetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE).unwrap_or(0) != 16 {
            return Err("o som deste vídeo está num formato que não dá para ler".into());
        }
        ir_para(&r, inicio_s)?;
        let c = canais as usize;
        let esperadas = ((fim - inicio_s) * f64::from(taxa)) as usize * c;
        let mut som: Vec<i16> = Vec::new();
        while som.len() < esperadas {
            let Some((s, pts)) = proxima(&r, AUDIO, &mut false)? else { break };
            let m = s.ConvertToContiguousBuffer().map_err(falha)?;
            let (mut p, mut n) = (std::ptr::null_mut(), 0u32);
            m.Lock(&mut p, None, Some(&mut n)).map_err(falha)?;
            let novas: Vec<i16> = std::slice::from_raw_parts(p, n as usize).as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b)).collect();
            let _ = m.Unlock();
            // o pedaço vai para o instante dele: o que falta vira silêncio, o que veio antes do começo sai
            let lugar = ((pts - inicio_s) * f64::from(taxa)).round() as i64 * c as i64;
            let pular = if lugar < 0 { lugar.unsigned_abs() as usize } else { 0 };
            let lugar = (lugar.max(0) as usize).min(esperadas);
            // emendas de um ou dois milissegundos são só arredondamento do instante
            if lugar > som.len() + taxa as usize / 500 * c {
                som.resize(lugar, 0);
            }
            som.extend(novas.into_iter().skip(pular));
        }
        som.truncate(esperadas);
        Ok((!som.is_empty()).then(|| preparar_som(taxa, canais as u16, som)))
    }
}

// ─── gravar ──────────────────────────────────────────────────────────────────────────────────────

pub(super) struct Escritor {
    // a ordem importa: o escritor sai antes do Media Foundation
    w: IMFSinkWriter,
    mf: Ligado,
    video: u32,
    audio: Option<(u32, Som)>,
    /// amostras de som já gravadas
    tocadas: usize,
    largura: usize,
    altura: usize,
    fps: u32,
    quadros: u64,
    nv12: Vec<u8>,
}

/// Quanto o vídeo ocupa por segundo: folgado, para o modelo não perder detalhe na gravação.
fn taxa_de_bits(l: u32, a: u32, fps: u32) -> u32 {
    (f64::from(l) * f64::from(a) * f64::from(fps) * 0.2).clamp(2e6, 40e6) as u32
}

impl Escritor {
    pub(super) fn criar(caminho: &Path, l: u32, a: u32, fps: u32, som: Option<Som>) -> Result<Self, String> {
        let falha = |e: windows::core::Error| erro("não deu para gravar o vídeo", &e);
        let mf = Ligado::novo()?;
        let nome = largo(caminho);
        let som = som.filter(|s| !s.amostras.is_empty() && matches!(s.canais, 1 | 2)).map(|s| preparar_som(s.taxa, s.canais, s.amostras));
        // SAFETY: interfaces válidas; `nome` termina em zero e vive até o fim.
        unsafe {
            let at = mf.atributos()?;
            at.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_MPEG4)
                .and_then(|()| at.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1))
                .map_err(falha)?;
            let w: IMFSinkWriter =
                criar("não deu para criar o arquivo de vídeo", |p| (mf.f.escritor)(PCWSTR(nome.as_ptr()), std::ptr::null_mut(), at.as_raw(), p))?;
            // o que quem toca supõe quando o arquivo não diz: 601 nos vídeos pequenos, 709 em HD
            let matriz = if e_hd(a as usize) { MFVideoTransferMatrix_BT709 } else { MFVideoTransferMatrix_BT601 };
            let quadro = |t: &IMFMediaType| {
                t.SetUINT64(&MF_MT_FRAME_SIZE, par(l, a))?;
                t.SetUINT64(&MF_MT_FRAME_RATE, par(fps, 1))?;
                t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, par(1, 1))?;
                t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
                t.SetUINT32(&MF_MT_YUV_MATRIX, matriz.0 as u32)?;
                t.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)
            };
            let sai = mf.tipo(&MFMediaType_Video, &MFVideoFormat_H264)?;
            quadro(&sai).map_err(falha)?;
            sai.SetUINT32(&MF_MT_AVG_BITRATE, taxa_de_bits(l, a, fps)).map_err(falha)?;
            // 100 = High
            sai.SetUINT32(&MF_MT_MPEG2_PROFILE, 100).map_err(falha)?;
            let video = w.AddStream(&sai).map_err(falha)?;
            let entra = mf.tipo(&MFMediaType_Video, &MFVideoFormat_NV12)?;
            quadro(&entra).map_err(falha)?;
            entra.SetUINT32(&MF_MT_DEFAULT_STRIDE, l).map_err(falha)?;
            w.SetInputMediaType(video, &entra, None).map_err(falha)?;
            let audio = match som {
                Some(s) => {
                    let comum = |t: &IMFMediaType| {
                        t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
                        t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, s.taxa)?;
                        t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, s.canais.into())
                    };
                    let sai = mf.tipo(&MFMediaType_Audio, &MFAudioFormat_AAC)?;
                    // 192 kbit/s, um dos valores que o codificador aceita
                    comum(&sai).and_then(|()| sai.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 24_000)).map_err(falha)?;
                    let i = w.AddStream(&sai).map_err(falha)?;
                    let entra = mf.tipo(&MFMediaType_Audio, &MFAudioFormat_PCM)?;
                    let bloco = u32::from(s.canais) * 2;
                    comum(&entra)
                        .and_then(|()| entra.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, bloco))
                        .and_then(|()| entra.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, bloco * s.taxa))
                        .and_then(|()| w.SetInputMediaType(i, &entra, None))
                        .map_err(falha)?;
                    Some((i, s))
                }
                None => None,
            };
            w.BeginWriting().map_err(falha)?;
            Ok(Self { w, mf, video, audio, tocadas: 0, largura: l as usize, altura: a as usize, fps, quadros: 0, nv12: Vec::new() })
        }
    }

    pub(super) fn quadro(&mut self, rgb: &[u8]) -> Result<(), String> {
        para_nv12(rgb, self.largura, self.altura, &mut self.nv12);
        let em = |n: u64| (n as f64 * UNIDADES / f64::from(self.fps)).round() as i64;
        let (t, fim) = (em(self.quadros), em(self.quadros + 1));
        let s = self.mf.amostra(&self.nv12, t, fim - t)?;
        // SAFETY: interfaces válidas.
        unsafe { self.w.WriteSample(self.video, &s) }.map_err(|e| erro("não deu para gravar o vídeo", &e))?;
        self.quadros += 1;
        self.som_ate(self.quadros as f64 / f64::from(self.fps))
    }

    /// O som acompanha o vídeo de perto, e acaba com ele.
    fn som_ate(&mut self, s: f64) -> Result<(), String> {
        let Some((i, som)) = &self.audio else { return Ok(()) };
        let c = usize::from(som.canais);
        let ate = ((s * f64::from(som.taxa)) as usize * c).min(som.amostras.len());
        if ate <= self.tocadas {
            return Ok(());
        }
        let em = |n: usize| ((n / c) as f64 * UNIDADES / f64::from(som.taxa)).round() as i64;
        let bytes: Vec<u8> = som.amostras[self.tocadas..ate].iter().flat_map(|a| a.to_le_bytes()).collect();
        let a = self.mf.amostra(&bytes, em(self.tocadas), em(ate) - em(self.tocadas))?;
        // SAFETY: interfaces válidas.
        unsafe { self.w.WriteSample(*i, &a) }.map_err(|e| erro("não deu para gravar o som", &e))?;
        self.tocadas = ate;
        Ok(())
    }

    pub(super) fn fechar(self) -> Result<(), String> {
        if self.quadros == 0 {
            return Err("o vídeo não tem nenhum quadro".into());
        }
        // SAFETY: interface válida; nada é gravado depois.
        unsafe { self.w.Finalize() }.map_err(|e| erro("não deu para terminar o vídeo", &e))
    }
}

fn e_hd(altura: usize) -> bool {
    altura >= 720
}

/// RGB → NV12 na faixa de vídeo (16 a 235). A cor é a média de cada bloco de 2×2.
fn para_nv12(rgb: &[u8], l: usize, a: usize, saida: &mut Vec<u8>) {
    // vermelho e azul no brilho, conforme a norma
    let (kr, kb) = if e_hd(a) { (0.2126f32, 0.0722f32) } else { (0.299, 0.114) };
    let kg = 1.0 - kr - kb;
    saida.clear();
    saida.resize(l * a * 3 / 2, 0);
    let (brilho, cor) = saida.split_at_mut(l * a);
    for (y, p) in brilho.iter_mut().zip(rgb.as_chunks::<3>().0) {
        let v = kr * f32::from(p[0]) + kg * f32::from(p[1]) + kb * f32::from(p[2]);
        *y = (16.0 + v * 219.0 / 255.0 + 0.5) as u8;
    }
    for (j, linha) in cor.chunks_exact_mut(l).enumerate() {
        for (i, uv) in linha.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            let mut m = [0.0f32; 3];
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let p = ((j * 2 + dy) * l + i * 2 + dx) * 3;
                for (s, x) in m.iter_mut().zip(&rgb[p..p + 3]) {
                    *s += f32::from(*x) / 4.0;
                }
            }
            let v = kr * m[0] + kg * m[1] + kb * m[2];
            uv[0] = (128.5 + (m[2] - v) / (2.0 * (1.0 - kb)) * 224.0 / 255.0) as u8;
            uv[1] = (128.5 + (m[0] - v) / (2.0 * (1.0 - kr)) * 224.0 / 255.0) as u8;
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn as_cores_na_faixa_de_video() {
        let mut s = Vec::new();
        for (rgb, esperado) in [([0u8, 0, 0], [16, 128, 128]), ([255, 255, 255], [235, 128, 128]), ([255, 0, 0], [81, 90, 240])] {
            para_nv12(&rgb.repeat(4), 2, 2, &mut s);
            assert_eq!(s.len(), 6);
            for (tem, quer) in [s[0], s[4], s[5]].iter().zip(esperado) {
                assert!((i32::from(*tem) - quer).abs() <= 1, "{rgb:?}: {s:?}");
            }
        }
    }

    #[test]
    fn copia_so_a_parte_visivel_nos_dois_sentidos() {
        // 2×2 com uma coluna e uma linha que não se veem
        let f = Formato { largura: 3, altura: 3, passo: 12, visivel: (0, 0, 2, 2), ponto: 1.0 };
        let mut b = vec![0u8; 36];
        b[2] = 7; // vermelho do primeiro ponto
        b[12] = 9; // azul do primeiro ponto da segunda linha
        let i = copiar(&b, 0, 12, &f).unwrap();
        assert_eq!((i.dimensions(), i.get_pixel(0, 0).0, i.get_pixel(0, 1).0), ((2, 2), [7, 0, 0], [0, 0, 9]));
        // de baixo para cima, a primeira linha vista é a última da memória
        assert_eq!(copiar(&b, 12, -12, &f).unwrap().get_pixel(0, 1).0, [7, 0, 0]);
        // memória curta não é lida além do fim
        assert!(copiar(&b[..19], 0, 12, &f).is_none());
        assert!(copiar(&b, 0, -12, &f).is_none());
    }

    #[test]
    fn os_limites_do_trecho() {
        let i = Informacoes { duracao_s: 10.0, ..Default::default() };
        assert_eq!(fim_do_trecho(&i, 2.0, 0.0), Ok(10.0));
        assert_eq!(fim_do_trecho(&i, 2.0, 3.0), Ok(5.0));
        assert_eq!(fim_do_trecho(&i, 2.0, 30.0), Ok(10.0));
        assert!(fim_do_trecho(&i, 10.0, 1.0).is_err());
        let sem = Informacoes::default();
        assert!(fim_do_trecho(&sem, 0.0, 0.0).is_err() && fim_do_trecho(&sem, 0.0, 5.0).is_ok());
        assert!(fim_do_trecho(&Informacoes { duracao_s: 1e5, ..sem }, 0.0, 0.0).is_err());
    }
}
