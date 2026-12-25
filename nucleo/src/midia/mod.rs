//! Ler e gravar vídeo com o que o Windows já tem (Media Foundation): nenhum programa a mais, nada sai do computador.
//!
//! O vídeo é entrada não confiável: só MP4/MOV e WebM/MKV (pelo conteúdo, não pela extensão), com limite de tamanho, de
//! resolução e de duração. Quem decodifica é uma linha de execução separada, que entrega um quadro por vez: o vídeo inteiro
//! nunca fica na memória, e um arquivo que trave o decodificador vira erro em vez de prender quem lê.
//!
//! ```text
//! mod.rs ── limites, cadência, marca de IA       media_foundation.rs ── a conversa com o Windows
//! ```

#[cfg(windows)]
mod media_foundation;

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, sync_channel};
use std::time::Duration;

/// O maior arquivo aceito.
pub const MAX_BYTES: u64 = 8 << 30;
/// O maior lado do vídeo de entrada (4K deitado ou em pé).
pub const MAX_LADO: u32 = 4096;
/// O maior trecho lido de uma vez.
pub const MAX_TRECHO_S: f64 = 600.0;
pub const MAX_FPS: u32 = 120;
/// Sem um quadro novo neste tempo, o arquivo é dado como travado. Folgado: antes do primeiro quadro pode haver muito a pular.
const PACIENCIA: Duration = Duration::from_secs(90);
/// Quadros prontos à espera de quem lê.
const ADIANTADOS: usize = 2;

const TRAVOU: &str = "o Windows não conseguiu ler este vídeo a tempo: o arquivo pode estar corrompido. Tente convertê-lo para MP4 (H.264)";
#[cfg(not(windows))]
const SO_NO_WINDOWS: &str = "ler e gravar vídeo só funciona no Windows";

/// Um quadro em RGB de 8 bits, linha por linha de cima para baixo, já na orientação certa.
#[derive(Clone, Debug, PartialEq)]
pub struct Quadro {
    pub largura: u32,
    pub altura: u32,
    pub rgb: Vec<u8>,
    /// segundos desde o começo do TRECHO pedido
    pub t_s: f64,
}

impl Quadro {
    pub fn imagem(self) -> Option<image::RgbImage> {
        image::RgbImage::from_raw(self.largura, self.altura, self.rgb)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize)]
pub struct Informacoes {
    pub duracao_s: f64,
    /// já com a rotação aplicada
    pub largura: u32,
    pub altura: u32,
    pub fps: f64,
    pub tem_som: bool,
}

/// Som em PCM de 16 bits, com os canais intercalados.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Som {
    pub taxa: u32,
    /// 1 ou 2
    pub canais: u16,
    pub amostras: Vec<i16>,
}

/// O que foi feito com IA, para a marca do arquivo (vocabulário do IPTC).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarcaDeIa {
    /// tudo saiu do modelo
    Gerado,
    /// um vídeo filmado, com partes trocadas pelo modelo
    Editado,
}

// ─── o que entra ─────────────────────────────────────────────────────────────────────────────────

/// Um arquivo deste computador, de um tipo aceito e com tamanho aceitável.
fn conferir(caminho: &Path) -> Result<PathBuf, String> {
    let texto = caminho.to_string_lossy();
    // um endereço de rede faria o Windows mandar as credenciais da pessoa para outro computador
    let de_rede = |t: &str| (t.starts_with(r"\\") || t.starts_with("//")) && !(t.starts_with(r"\\?\") && t.as_bytes().get(5) == Some(&b':'));
    if !caminho.is_absolute() || de_rede(&texto) {
        return Err("o vídeo precisa ser um arquivo deste computador, com o caminho completo".into());
    }
    let m = std::fs::metadata(caminho).map_err(|e| format!("não deu para abrir o vídeo {texto}: {e}"))?;
    if !m.is_file() {
        return Err(format!("{texto} não é um arquivo de vídeo"));
    }
    if m.len() > MAX_BYTES {
        return Err(format!("o vídeo tem {}; o máximo é {}", crate::sistema::humano(m.len()), crate::sistema::humano(MAX_BYTES)));
    }
    let mut comeco = [0u8; 12];
    let lidos = std::fs::File::open(caminho).and_then(|mut f| f.read(&mut comeco)).map_err(|e| format!("não deu para ler o vídeo: {e}"))?;
    if tipo(&comeco[..lidos]).is_none() {
        return Err("este arquivo não é um vídeo MP4, MOV, WebM ou MKV".into());
    }
    Ok(caminho.to_path_buf())
}

/// O tipo do arquivo pelo começo dele. Listas de reprodução e outros formatos que apontam para fora ficam de fora.
pub fn tipo(comeco: &[u8]) -> Option<&'static str> {
    match comeco {
        [_, _, _, _, b'f', b't', b'y', b'p', ..] => Some("video/mp4"),
        [0x1a, 0x45, 0xdf, 0xa3, ..] => Some("video/webm"),
        _ => None,
    }
}

fn conferir_resolucao(l: u32, a: u32) -> Result<(), String> {
    if l < 16 || a < 16 || l > MAX_LADO || a > MAX_LADO {
        return Err(format!("o vídeo tem {l}×{a}; cada lado precisa ter de 16 a {MAX_LADO} pontos"));
    }
    Ok(())
}

/// O tamanho de saída: a proporção de tela do original, com o lado maior em até `lado_max` (0 = sem limite); nunca aumenta.
fn caber(l: u32, a: u32, lado_max: u32) -> (u32, u32) {
    let maior = l.max(a);
    if lado_max == 0 || maior <= lado_max {
        return (l, a);
    }
    let menor = |x: u32| ((u64::from(x) * u64::from(lado_max) + u64::from(maior) / 2) / u64::from(maior)).max(1) as u32;
    (menor(l), menor(a))
}

/// Gira no sentido do relógio para desfazer a rotação que o arquivo declara.
fn girar(img: image::RgbImage, graus: u32) -> image::RgbImage {
    use image::imageops::{rotate90, rotate180, rotate270};
    match graus {
        90 => rotate90(&img),
        180 => rotate180(&img),
        270 => rotate270(&img),
        _ => img,
    }
}

/// De um vídeo de cadência qualquer (até variável) para quadros em instantes fixos: cada instante leva o último quadro que já
/// tinha aparecido.
#[derive(Clone, Copy, Debug)]
struct Cadencia {
    inicio_s: f64,
    fps: f64,
    /// quantos quadros saem ao todo
    total: u64,
    feitos: u64,
}

impl Cadencia {
    /// `fim_s`: onde o trecho acaba no arquivo.
    fn nova(inicio_s: f64, fim_s: f64, fps: f64) -> Self {
        // um trecho de 2 s a 16 qps tem 32 quadros; a folga é para o arredondamento da duração
        let total = ((fim_s - inicio_s) * fps - 1e-3).ceil().max(1.0) as u64;
        Self { inicio_s, fps, total, feitos: 0 }
    }

    /// Quantos instantes passam antes de `pts` (o quadro anterior vale para eles). `None` = até o fim.
    fn antes_de(&self, pts: Option<f64>) -> u64 {
        let faltam = self.total - self.feitos;
        let Some(pts) = pts else { return faltam };
        // o arquivo arredonda os instantes, até para o milissegundo: um quadro que chega um nada depois ainda é o daquele instante
        let ate = ((pts - self.inicio_s) * self.fps - 0.05).ceil().max(0.0) as u64;
        ate.saturating_sub(self.feitos).min(faltam)
    }

    fn instante(&self) -> f64 {
        self.feitos as f64 / self.fps
    }

    fn acabou(&self) -> bool {
        self.feitos >= self.total
    }
}

// ─── ler ─────────────────────────────────────────────────────────────────────────────────────────

type Entrega = Result<Quadro, String>;

/// Os quadros de um trecho, um por vez. Um erro no meio vem como item, e é o último.
pub struct LeitorVideo {
    quadros: Receiver<Entrega>,
    informacoes: Informacoes,
    total: u64,
    acabou: bool,
}

impl LeitorVideo {
    /// O arquivo inteiro, e não só o trecho.
    pub fn informacoes(&self) -> Informacoes {
        self.informacoes
    }

    /// Quantos quadros o trecho deve ter (o arquivo pode acabar um pouco antes do que diz).
    pub fn quadros_previstos(&self) -> u64 {
        self.total
    }
}

impl Iterator for LeitorVideo {
    type Item = Entrega;

    fn next(&mut self) -> Option<Entrega> {
        if self.acabou {
            return None;
        }
        let r = match self.quadros.recv_timeout(PACIENCIA) {
            Ok(r) => Some(r),
            Err(RecvTimeoutError::Disconnected) => None,
            Err(RecvTimeoutError::Timeout) => Some(Err(TRAVOU.into())),
        };
        self.acabou = !matches!(r, Some(Ok(_)));
        r
    }
}

struct Trecho {
    caminho: PathBuf,
    inicio_s: f64,
    duracao_s: f64,
    fps: u32,
    lado_max: u32,
}

/// Abre um trecho do vídeo. `duracao_s` 0 = até o fim; `fps` 0 = a cadência do arquivo; `lado_max` 0 = o tamanho do arquivo.
pub fn abrir(caminho: &Path, inicio_s: f64, duracao_s: f64, fps: u32, lado_max: u32) -> Result<LeitorVideo, String> {
    if !inicio_s.is_finite() || !duracao_s.is_finite() || inicio_s < 0.0 || duracao_s < 0.0 {
        return Err("o trecho do vídeo não é válido".into());
    }
    if fps > MAX_FPS {
        return Err(format!("quadros por segundo: de 1 a {MAX_FPS}"));
    }
    let t = Trecho { caminho: conferir(caminho)?, inicio_s, duracao_s, fps, lado_max };
    let (abriu, espera) = sync_channel::<Result<(Informacoes, u64), String>>(1);
    let (tx, quadros) = sync_channel::<Entrega>(ADIANTADOS);
    em_separado("ler video", move || ler_trecho(&t, &abriu, &tx))?;
    let (informacoes, total) = esperar(&espera)?;
    Ok(LeitorVideo { quadros, informacoes, total, acabou: false })
}

/// Duração, tamanho, cadência e se tem som.
pub fn informacoes(caminho: &Path) -> Result<Informacoes, String> {
    let c = conferir(caminho)?;
    let (tx, rx) = sync_channel(1);
    em_separado("ver video", move || {
        let _ = tx.send(ver(&c));
    })?;
    esperar(&rx)
}

/// O som de um trecho, ou `None` quando o vídeo não tem. `duracao_s` 0 = até o fim.
pub fn som(caminho: &Path, inicio_s: f64, duracao_s: f64) -> Result<Option<Som>, String> {
    let c = conferir(caminho)?;
    let (tx, rx) = sync_channel(1);
    em_separado("ler som", move || {
        let _ = tx.send(ler_som(&c, inicio_s, duracao_s));
    })?;
    esperar(&rx)
}

fn em_separado(nome: &str, f: impl FnOnce() + Send + 'static) -> Result<(), String> {
    std::thread::Builder::new().name(nome.into()).spawn(f).map(|_| ()).map_err(|e| format!("não deu para abrir o vídeo: {e}"))
}

fn esperar<T>(rx: &Receiver<Result<T, String>>) -> Result<T, String> {
    match rx.recv_timeout(PACIENCIA) {
        Ok(r) => r,
        Err(RecvTimeoutError::Timeout) => Err(TRAVOU.into()),
        Err(RecvTimeoutError::Disconnected) => Err("o leitor de vídeo do Windows falhou com este arquivo".into()),
    }
}

#[cfg(windows)]
use self::media_foundation::{ler_som, ler_trecho, ver};

#[cfg(not(windows))]
fn ler_trecho(_: &Trecho, abriu: &std::sync::mpsc::SyncSender<Result<(Informacoes, u64), String>>, _: &std::sync::mpsc::SyncSender<Entrega>) {
    let _ = abriu.send(Err(SO_NO_WINDOWS.into()));
}
#[cfg(not(windows))]
fn ver(_: &Path) -> Result<Informacoes, String> {
    Err(SO_NO_WINDOWS.into())
}
#[cfg(not(windows))]
fn ler_som(_: &Path, _: f64, _: f64) -> Result<Option<Som>, String> {
    Err(SO_NO_WINDOWS.into())
}

/// Põe o som na taxa e nos canais que o AAC do Windows aceita: 44,1 ou 48 kHz, um ou dois canais.
fn preparar_som(taxa: u32, canais: u16, amostras: Vec<i16>) -> Som {
    let c = usize::from(canais.max(1));
    let saem = c.min(2);
    let amostras: Vec<i16> = if c <= 2 {
        amostras
    } else {
        // esquerda e direita, mais o centro quando há: a voz costuma vir nele
        amostras
            .chunks_exact(c)
            .flat_map(|q| {
                let meio = i32::from(q[2]) * 7 / 10;
                [q[0], q[1]].map(|x| (i32::from(x) + meio).clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16)
            })
            .collect()
    };
    if matches!(taxa, 44_100 | 48_000) || amostras.len() < 2 * saem || taxa == 0 {
        return Som { taxa, canais: saem as u16, amostras };
    }
    let (n, passo) = (amostras.len() / saem, f64::from(taxa) / 48_000.0);
    let m = (n as f64 / passo) as usize;
    let mut r = Vec::with_capacity(m * saem);
    for i in 0..m {
        let p = i as f64 * passo;
        let (a, f) = ((p as usize).min(n - 1), p.fract());
        let b = (a + 1).min(n - 1);
        for k in 0..saem {
            r.push((f64::from(amostras[a * saem + k]) * (1.0 - f) + f64::from(amostras[b * saem + k]) * f).round() as i16);
        }
    }
    Som { taxa: 48_000, canais: saem as u16, amostras: r }
}

// ─── gravar ──────────────────────────────────────────────────────────────────────────────────────

/// Grava um MP4 (H.264, com som AAC opcional). Os quadros vão um a um; `fechar` termina o arquivo e põe a marca de IA. Sem
/// `fechar`, o arquivo fica pela metade: quem grava usa um nome provisório.
pub struct EscritorMp4 {
    #[cfg(windows)]
    dentro: self::media_foundation::Escritor,
    caminho: PathBuf,
    largura: u32,
    altura: u32,
}

impl EscritorMp4 {
    /// `largura` e `altura` precisam ser pares.
    pub fn criar(caminho: &Path, largura: u32, altura: u32, fps: u32, som: Option<Som>) -> Result<Self, String> {
        if !largura.is_multiple_of(2) || !altura.is_multiple_of(2) || !(64..=MAX_LADO).contains(&largura) || !(64..=MAX_LADO).contains(&altura) {
            return Err(format!("não dá para gravar um vídeo de {largura}×{altura}"));
        }
        if !(1..=MAX_FPS).contains(&fps) {
            return Err(format!("quadros por segundo: de 1 a {MAX_FPS}"));
        }
        #[cfg(windows)]
        {
            let dentro = self::media_foundation::Escritor::criar(caminho, largura, altura, fps, som)?;
            Ok(Self { dentro, caminho: caminho.to_path_buf(), largura, altura })
        }
        #[cfg(not(windows))]
        {
            let _ = (caminho, som);
            Err(SO_NO_WINDOWS.into())
        }
    }

    pub fn quadro(&mut self, rgb: &[u8]) -> Result<(), String> {
        if rgb.len() != self.largura as usize * self.altura as usize * 3 {
            return Err("o quadro não tem o tamanho do vídeo".into());
        }
        #[cfg(windows)]
        self.dentro.quadro(rgb)?;
        Ok(())
    }

    pub fn fechar(self, marca: MarcaDeIa) -> Result<(), String> {
        #[cfg(windows)]
        self.dentro.fechar()?;
        marcar(&self.caminho, marca).map_err(|e| format!("não deu para marcar o vídeo como feito por IA: {e}"))
    }
}

/// O XMP num MP4 fica numa caixa `uuid` com este número (norma do XMP, parte 3).
const UUID_XMP: [u8; 16] = [0xbe, 0x7a, 0xcf, 0xcb, 0x97, 0xa9, 0x42, 0xe8, 0x9c, 0x71, 0x99, 0x94, 0x91, 0xe3, 0xaf, 0xac];

fn xmp(marca: MarcaDeIa) -> String {
    let tipo = match marca {
        MarcaDeIa::Gerado => "trainedAlgorithmicMedia",
        MarcaDeIa::Editado => "compositeWithTrainedAlgorithmicMedia",
    };
    format!(
        "<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\
<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\
<rdf:Description rdf:about=\"\" xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" \
xmlns:Iptc4xmpExt=\"http://iptc.org/std/Iptc4xmpExt/2008-02-29/\" xmp:CreatorTool=\"motor-llm\" \
Iptc4xmpExt:DigitalSourceType=\"http://cv.iptc.org/newscodes/digitalsourcetype/{tipo}\">\
<dc:description><rdf:Alt><rdf:li xml:lang=\"x-default\">AI-generated video / Vídeo feito por inteligência artificial</rdf:li></rdf:Alt></dc:description>\
</rdf:Description></rdf:RDF></x:xmpmeta><?xpacket end=\"r\"?>"
    )
}

/// Acrescenta a marca no fim do MP4: nada do que já está gravado muda de lugar.
fn marcar(caminho: &Path, marca: MarcaDeIa) -> std::io::Result<()> {
    let x = xmp(marca);
    let mut caixa = Vec::with_capacity(x.len() + 24);
    caixa.extend(((x.len() + 24) as u32).to_be_bytes());
    caixa.extend(b"uuid");
    caixa.extend(UUID_XMP);
    caixa.extend(x.as_bytes());
    let mut f = std::fs::OpenOptions::new().append(true).open(caminho)?;
    f.write_all(&caixa)?;
    f.sync_all()
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn so_aceita_video_deste_computador() {
        assert_eq!(tipo(b"\0\0\0\x20ftypisom"), Some("video/mp4"));
        assert_eq!(tipo(&[0x1a, 0x45, 0xdf, 0xa3, 1]), Some("video/webm"));
        for ruim in [&b"#EXTM3U"[..], b"<asx version", b"RIFF\0\0\0\0AVI ", b""] {
            assert_eq!(tipo(ruim), None);
        }
        for ruim in [r"\\servidor\pasta\a.mp4", "//servidor/pasta/a.mp4", r"\\?\UNC\servidor\a.mp4", "a.mp4", r"C:\nao\existe.mp4"] {
            assert!(conferir(Path::new(ruim)).is_err(), "{ruim}");
        }
        assert!(conferir_resolucao(3840, 2160).is_ok() && conferir_resolucao(7680, 4320).is_err() && conferir_resolucao(0, 10).is_err());
    }

    #[test]
    fn o_tamanho_guarda_a_proporcao() {
        assert_eq!(caber(1920, 1080, 960), (960, 540));
        assert_eq!(caber(1080, 1920, 960), (540, 960));
        assert_eq!(caber(640, 480, 960), (640, 480));
        assert_eq!(caber(640, 480, 0), (640, 480));
        assert_eq!(caber(4096, 16, 64), (64, 1));
    }

    #[test]
    fn a_rotacao_e_desfeita_no_sentido_do_relogio() {
        let mut i = image::RgbImage::new(2, 1);
        i.put_pixel(0, 0, image::Rgb([9, 0, 0]));
        let r = girar(i.clone(), 90);
        assert_eq!((r.dimensions(), r.get_pixel(0, 0)[0]), ((1, 2), 9));
        assert_eq!(girar(i.clone(), 180).get_pixel(1, 0)[0], 9);
        assert_eq!(girar(i.clone(), 270).get_pixel(0, 1)[0], 9);
        assert_eq!(girar(i.clone(), 0), i);
    }

    /// Passa os instantes do arquivo e devolve qual quadro dele cada quadro de saída leva.
    fn escolhidos(pts: &[f64], inicio: f64, fim: f64, fps: f64) -> Vec<usize> {
        let (mut c, mut r) = (Cadencia::nova(inicio, fim, fps), Vec::new());
        for i in 0..pts.len() {
            // o primeiro quadro vale também para o que vem antes dele
            for _ in 0..c.antes_de(pts.get(i + 1).copied()) {
                r.push(i);
                c.feitos += 1;
            }
        }
        r
    }

    #[test]
    fn a_cadencia_repete_e_pula_quadros() {
        let a30: Vec<f64> = (0..30).map(|i| f64::from(i) / 30.0).collect();
        assert_eq!(escolhidos(&a30, 0.0, 1.0, 15.0), (0..15).map(|i| i * 2).collect::<Vec<_>>());
        assert_eq!(escolhidos(&a30, 0.0, 1.0, 30.0), (0..30).collect::<Vec<_>>());
        assert_eq!(escolhidos(&a30, 0.0, 1.0, 60.0).len(), 60);
        // instantes arredondados para o milissegundo, como no WebM
        let a60: Vec<f64> = (0..60).map(|i| (f64::from(i) / 60.0 * 1e3).round() / 1e3).collect();
        assert_eq!(escolhidos(&a60, 0.0, 1.0, 60.0), (0..60).collect::<Vec<_>>());
        // do meio, e com um buraco no arquivo
        assert_eq!(escolhidos(&a30, 0.5, 0.7, 10.0), [15, 18]);
        assert_eq!(escolhidos(&[0.0, 0.1, 0.9], 0.0, 1.0, 4.0), [0, 1, 1, 1]);
        // o arquivo acaba antes do que disse: o último quadro completa
        assert_eq!(escolhidos(&[0.0, 0.5], 0.0, 2.0, 2.0), [0, 1, 1, 1]);
    }

    #[test]
    fn o_som_fica_no_que_o_aac_aceita() {
        let igual = preparar_som(44_100, 2, vec![1, 2, 3, 4]);
        assert_eq!((igual.taxa, igual.canais, igual.amostras.len()), (44_100, 2, 4));
        let dobro = preparar_som(24_000, 1, vec![100; 240]);
        assert_eq!((dobro.taxa, dobro.canais, dobro.amostras.len()), (48_000, 1, 480));
        assert!(dobro.amostras.iter().all(|a| *a == 100));
        let seis = preparar_som(48_000, 6, vec![10, 20, 100, 0, 0, 0]);
        assert_eq!((seis.canais, seis.amostras), (2, vec![80, 90]));
    }

    #[test]
    fn a_marca_vai_no_fim_do_arquivo() {
        let p = std::env::temp_dir().join(format!("motor-midia-{}.mp4", std::process::id()));
        std::fs::write(&p, b"antes").unwrap();
        marcar(&p, MarcaDeIa::Editado).unwrap();
        let b = std::fs::read(&p).unwrap();
        let _ = std::fs::remove_file(&p);
        assert!(b.starts_with(b"antes") && &b[9..13] == b"uuid" && b[13..29] == UUID_XMP);
        assert_eq!(u32::from_be_bytes(b[5..9].try_into().unwrap()) as usize, b.len() - 5);
        assert!(String::from_utf8_lossy(&b[29..]).contains("compositeWithTrainedAlgorithmicMedia"));
    }
}
