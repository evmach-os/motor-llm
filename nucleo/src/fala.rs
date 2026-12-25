//! Fala → texto (contrato v5): os modelos Whisper, o download deles e a transcrição, tudo nesta máquina e na CPU —
//! nenhuma VRAM é usada. O modelo só vai para a memória no primeiro pedido e sai sozinho depois de um tempo parado.
//!
//! PRIVACIDADE: o áudio vive só durante o pedido. Nem ele nem o texto vão para o disco, o registro ou o painel.

use crate::cadastro;
use crate::nivel::{self, Uso};
use crate::registro::Registro;
use crate::saida::Falha;
use protocolo::externo as ex;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// De onde vêm: os arquivos oficiais do whisper.cpp (licença MIT), numa versão fixa e com o hash conferido.
macro_rules! do_whisper {
    ($arquivo:literal) => {
        concat!("https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/", $arquivo)
    };
}

pub struct ModeloFala {
    pub nome: &'static str,
    /// de onde vem (vazio = apontado pela pessoa)
    url: &'static str,
    /// só no apontado: onde a pessoa o guarda
    caminho: &'static str,
    /// adicionado pela pessoa: passa pelo teste noutro processo antes de valer
    adicionado: bool,
    pub descricao: &'static str,
    pub bytes: u64,
    /// pico de RAM (a placa não é usada)
    pub uso: Uso,
    sha256: &'static str,
}

/// O primeiro é o recomendado.
pub const MODELOS: &[ModeloFala] = &[
    ModeloFala {
        nome: "whisper-small",
        url: do_whisper!("ggml-small-q5_1.bin"),
        caminho: "",
        adicionado: false,
        descricao: "Whisper small — o recomendado: entende bem português. Cerca de 0,9 GB de RAM em uso. MIT",
        bytes: 190_085_487,
        uso: Uso { vram: 0, ram: 966_000_000, medido: true },
        sha256: "ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb",
    },
    ModeloFala {
        nome: "whisper-base",
        url: do_whisper!("ggml-base-q5_1.bin"),
        caminho: "",
        adicionado: false,
        descricao: "Whisper base — cerca de 3 vezes mais rápido, erra mais palavras curtas. Cerca de 0,7 GB de RAM em uso. MIT",
        bytes: 59_707_625,
        uso: Uso { vram: 0, ram: 752_000_000, medido: true },
        sha256: "422f1ae452ade6f30a004d7e5c6a43195e4433bc370bf23fac9cc591f01a8898",
    },
    ModeloFala {
        nome: "whisper-large-v3-turbo",
        url: do_whisper!("ggml-large-v3-turbo-q5_0.bin"),
        caminho: "",
        adicionado: false,
        descricao: "Whisper large-v3-turbo — o mais preciso, para processador forte. Mais de 1 GB de RAM em uso. MIT",
        bytes: 574_041_195,
        uso: Uso { vram: 0, ram: 1_500_000_000, medido: false },
        sha256: "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2",
    },
];

/// Os que a pessoa adicionou.
static ADICIONADOS: cadastro::Extras<ModeloFala> = cadastro::Extras::novo();

/// O catálogo e os adicionados.
pub fn todos() -> Vec<&'static ModeloFala> {
    MODELOS.iter().chain(ADICIONADOS.lista()).collect()
}

pub fn trocar_adicionados(l: &[cadastro::Adicionado]) {
    use cadastro::preso;
    let um = |a: &cadastro::Adicionado| {
        let p = a.partes.first()?;
        Some(ModeloFala {
            nome: preso(&a.id),
            url: preso(&p.url),
            caminho: preso(&p.caminho),
            adicionado: true,
            descricao: preso(&a.descricao()),
            bytes: p.bytes,
            uso: a.uso(),
            sha256: preso(&p.sha256),
        })
    };
    ADICIONADOS.trocar(l.iter().filter_map(um).collect());
}

/// Sem pedidos por este tempo, o modelo sai da memória.
const PARADO: Duration = Duration::from_secs(5 * 60);

#[derive(Default, Clone)]
struct Baixando {
    baixados: u64,
    erro: String,
    andando: bool,
    sinal: Arc<AtomicBool>,
}

struct Carregado {
    nome: &'static str,
    modelo: fala::Modelo,
    usado: Instant,
}

pub struct Fala {
    pasta: PathBuf,
    registro: Arc<Registro>,
    downloads: Mutex<HashMap<&'static str, Baixando>>,
    /// uma transcrição por vez: quem chega espera
    carregado: Mutex<Option<Carregado>>,
    /// o nome do carregado, lido sem esperar uma transcrição em curso
    nome_carregado: Mutex<&'static str>,
    /// o pré-carregado: não sai por ficar parado
    fixo: Mutex<String>,
    escolhas: nivel::Escolhas,
}

fn falha(codigo: ex::CodigoErro, mensagem: impl Into<String>) -> Falha {
    Falha::nova(codigo, mensagem.into())
}

fn achar(nome: &str) -> Result<&'static ModeloFala, Falha> {
    if nome.is_empty() {
        return Ok(&MODELOS[0]);
    }
    if nivel::por_nivel(nome) {
        let mut f = falha(ex::CodigoErro::ModeloIndisponivel, nivel::sem_modelo(nome));
        f.motivo = "modelo_ausente".into();
        return Err(f);
    }
    todos().into_iter().find(|m| m.nome == nome).ok_or_else(|| falha(ex::CodigoErro::ModeloInexistente, format!("modelo de fala desconhecido: {nome}")))
}

/// O pico de memória de um modelo de transcrição.
pub fn uso_de(nome: &str) -> Option<Uso> {
    todos().into_iter().find(|m| m.nome == nome).map(|m| m.uso)
}

/// É um modelo de transcrição, ou um nível?
pub fn conferir_nome(nome: &str) -> Result<(), String> {
    if nivel::por_nivel(nome) {
        return nivel::ler(nome).map(|_| ());
    }
    achar(nome).map(|_| ()).map_err(|f| f.mensagem)
}

fn conferir_hash(caminho: &Path, esperado: &str) -> Result<(), String> {
    let mut f = std::fs::File::open(caminho).map_err(|e| e.to_string())?;
    let (mut h, mut buf) = (Sha256::new(), vec![0u8; 1 << 20]);
    loop {
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    let achado: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if achado == esperado { Ok(()) } else { Err("o arquivo do modelo de fala não confere com o original: baixe de novo".into()) }
}

impl Fala {
    pub fn abrir(dados: &Path, registro: Arc<Registro>) -> Arc<Self> {
        Arc::new(Self {
            pasta: dados.join("fala"),
            registro,
            downloads: Mutex::default(),
            carregado: Mutex::new(None),
            nome_carregado: Mutex::new(""),
            fixo: Mutex::default(),
            escolhas: nivel::Escolhas::default(),
        })
    }

    fn arquivo(&self, m: &ModeloFala) -> PathBuf {
        if !m.caminho.is_empty() {
            return PathBuf::from(m.caminho);
        }
        self.pasta.join(format!("{}.bin", m.nome))
    }

    fn baixado(&self, m: &ModeloFala) -> bool {
        self.arquivo(m).metadata().is_ok_and(|x| x.len() == m.bytes)
    }

    fn candidatos(&self) -> Vec<nivel::Candidato> {
        let (conta, carregado) = (nivel::Conta::agora("cpu", &Uso::default(), &Uso::default()), *self.nome_carregado.lock().unwrap());
        let todos = todos();
        let n = todos.len() as u32;
        todos
            .into_iter()
            .zip((0..n).rev())
            .map(|(x, preferencia)| nivel::Candidato {
                nome: x.nome.into(),
                uso: x.uso,
                cabe: conta.cabe(&x.uso, carregado == x.nome),
                pronto: self.baixado(x),
                carregado: carregado == x.nome,
                preferencia,
            })
            .collect()
    }

    pub fn na_memoria(&self) -> &'static str {
        *self.nome_carregado.lock().unwrap()
    }

    pub fn tem(&self, nome: &str) -> bool {
        todos().iter().any(|m| m.nome == nome && self.baixado(m))
    }

    /// O que está na memória agora.
    pub fn carregado(&self) -> Uso {
        uso_de(*self.nome_carregado.lock().unwrap()).unwrap_or_default()
    }

    /// O que o padrão vai ocupar quando alguém falar; `None` = nada baixado, ou já está na memória.
    pub fn por_carregar(&self, p: &crate::config::Padrao) -> Option<Uso> {
        self.em_uso(p).filter(|n| *self.nome_carregado.lock().unwrap() != *n).and_then(uso_de)
    }

    /// O modelo que transcreve agora: o padrão, ou a reserva quando ele não foi baixado. `None` = nenhum dos dois.
    pub fn em_uso(&self, p: &crate::config::Padrao) -> Option<&'static str> {
        // sem padrão escolhido, o recomendado
        let modelo = |nome: &str| achar(&self.escolhas.resolver(nome, || self.candidatos())?).ok();
        let principal = modelo(&p.modelo);
        let reserva = (!p.reserva.is_empty()).then(|| modelo(&p.reserva)).flatten();
        [principal, reserva].into_iter().flatten().find(|m| fala::cpu_serve() && self.baixado(m)).map(|m| m.nome)
    }

    pub fn estado(&self) -> ex::EstadoFala {
        let downloads = self.downloads.lock().unwrap();
        let carregado = *self.nome_carregado.lock().unwrap();
        let conta = nivel::Conta::agora("cpu", &Uso::default(), &Uso::default());
        ex::EstadoFala {
            disponivel: fala::cpu_serve(),
            modelos: todos()
                .into_iter()
                .enumerate()
                .map(|(i, m)| {
                    let d = downloads.get(m.nome).cloned().unwrap_or_default();
                    ex::ModeloFala {
                        nome: m.nome.into(),
                        descricao: m.descricao.into(),
                        bytes: m.bytes,
                        baixado: self.baixado(m),
                        baixando: d.andando,
                        bytes_baixados: d.baixados,
                        erro: d.erro,
                        carregado: carregado == m.nome,
                        recomendado: i == 0,
                        uso: Some(m.uso.no_contrato(conta.cabe(&m.uso, carregado == m.nome))),
                    }
                })
                .collect(),
        }
    }

    /// Começa a baixar em segundo plano (ou continua de onde parou). Acompanhe por [`Fala::estado`].
    pub fn baixar(self: &Arc<Self>, nome: &str) -> Result<(), Falha> {
        let m = achar(nome)?;
        if self.baixado(m) {
            return Ok(());
        }
        std::fs::create_dir_all(&self.pasta).map_err(|e| falha(ex::CodigoErro::Interno, format!("não deu para criar {}: {e}", self.pasta.display())))?;
        let precisa = m.bytes + (256 << 20);
        if let Some(livre) = crate::tresd::modelos::espaco_livre(&self.pasta)
            && livre < precisa
        {
            let h = crate::sistema::humano;
            return Err(falha(ex::CodigoErro::Interno, format!("falta espaço no disco: precisa de {} livres e há {}", h(precisa), h(livre))).com_motivo("sem_disco"));
        }
        let sinal = Arc::new(AtomicBool::new(false));
        {
            let mut d = self.downloads.lock().unwrap();
            if d.get(m.nome).is_some_and(|d| d.andando) {
                return Ok(());
            }
            d.insert(m.nome, Baixando { andando: true, sinal: sinal.clone(), ..Default::default() });
        }
        let eu = self.clone();
        std::thread::spawn(move || {
            let r = eu.baixar_agora(m, &sinal);
            let mut d = eu.downloads.lock().unwrap();
            let e = d.entry(m.nome).or_default();
            e.andando = false;
            e.erro = match r {
                _ if sinal.load(Ordering::Relaxed) => "cancelado: baixar de novo continua daqui".into(),
                Err(e) => e,
                Ok(()) => String::new(),
            };
            eu.registro.publicar(json!({ "tipo": "fala", "acao": "download", "modelo": m.nome, "erro": e.erro }));
        });
        Ok(())
    }

    fn baixar_agora(&self, m: &'static ModeloFala, sinal: &AtomicBool) -> Result<(), String> {
        std::fs::create_dir_all(&self.pasta).map_err(|e| format!("não deu para criar {}: {e}", self.pasta.display()))?;
        // só vira `<nome>.bin` depois de conferido: o ggml encerra o processo com um arquivo corrompido
        let novo = self.pasta.join(format!("{}.novo", m.nome));
        crate::baixar::baixar_arquivo(m.url, None, &novo, m.bytes, sinal, |feitos| {
            if let Some(d) = self.downloads.lock().unwrap().get_mut(m.nome) {
                d.baixados = feitos;
            }
        })?;
        if let Err(e) = conferir_hash(&novo, m.sha256) {
            let _ = std::fs::remove_file(&novo);
            return Err(e);
        }
        if m.adicionado
            && let Err(e) = cadastro::whisper::conferir(&novo, &|| sinal.load(Ordering::Relaxed))
        {
            if !sinal.load(Ordering::Relaxed) {
                let _ = std::fs::remove_file(&novo);
            }
            return Err(e);
        }
        std::fs::rename(&novo, self.arquivo(m)).map_err(|e| format!("disco: {e}"))
    }

    pub fn andamento_do_download(&self, m: &ModeloFala) -> crate::baixaveis::Andamento {
        let d = self.downloads.lock().unwrap().get(m.nome).cloned().unwrap_or_default();
        crate::baixaveis::Andamento { andando: d.andando, feitos: d.baixados, total: m.bytes, etapa: if d.andando { "baixando".into() } else { String::new() }, erro: d.erro }
    }

    pub fn cancelar_download(&self, nome: &str) {
        if let Some(d) = self.downloads.lock().unwrap().get(nome) {
            d.sinal.store(true, Ordering::Relaxed);
        }
    }

    pub(crate) fn fixar(&self, nome: &str) {
        *self.fixo.lock().unwrap() = nome.into();
    }

    /// Tira o modelo da memória (o arquivo fica).
    pub fn descarregar(&self) {
        *self.carregado.lock().unwrap() = None;
        *self.nome_carregado.lock().unwrap() = "";
    }

    /// Tira o modelo da memória se nenhuma transcrição está em andamento.
    pub fn soltar_se_parado(&self) -> bool {
        let Ok(mut c) = self.carregado.try_lock() else { return false };
        *c = None;
        *self.nome_carregado.lock().unwrap() = "";
        true
    }

    pub fn remover(&self, nome: &str) -> Result<(), Falha> {
        let m = achar(nome)?;
        if *self.nome_carregado.lock().unwrap() == m.nome {
            self.descarregar();
        }
        // o apontado é da pessoa: nunca sai do disco
        if !m.caminho.is_empty() {
            return Ok(());
        }
        let novo = self.pasta.join(format!("{}.novo", m.nome));
        for p in [crate::voz::pacote::parcial(&novo), novo, self.arquivo(m)] {
            cadastro::apagar_arquivo(&p).map_err(|e| falha(ex::CodigoErro::Interno, e))?;
        }
        Ok(())
    }

    /// Deixa o modelo na memória, sem transcrever nada (bloqueia). O que estava lá sai antes.
    pub fn carregar(self: &Arc<Self>, nome: &str) -> Result<(), Falha> {
        if !fala::cpu_serve() {
            return Err(falha(ex::CodigoErro::ModeloIndisponivel, "este processador não tem AVX2, que a transcrição de fala exige"));
        }
        let m = achar(nome)?;
        let mut c = self.carregado.lock().unwrap();
        self.garantir(&mut c, m, &AtomicBool::new(false))?.usado = Instant::now();
        Ok(())
    }

    /// Tira este modelo da memória; se o que está lá é outro, não mexe.
    pub fn descarregar_o(&self, nome: &str) {
        if *self.nome_carregado.lock().unwrap() == nome {
            self.descarregar();
        }
    }

    /// Abre o modelo, se ele ainda não é o que está na memória.
    fn garantir<'a>(self: &Arc<Self>, c: &'a mut Option<Carregado>, m: &'static ModeloFala, cancelada: &AtomicBool) -> Result<&'a mut Carregado, Falha> {
        if c.as_ref().is_none_or(|c| c.nome != m.nome) {
            if !self.baixado(m) {
                let mut f = falha(ex::CodigoErro::ModeloIndisponivel, format!("o modelo de fala {} ainda não foi baixado", m.nome));
                f.motivo = "modelo_ausente".into();
                return Err(f);
            }
            // solta o anterior antes: os dois juntos ocupariam a RAM à toa
            *c = None;
            *self.nome_carregado.lock().unwrap() = "";
            let livre = || {
                let livre = nivel::memoria().livre;
                if livre > 0 && livre < m.uso.ram {
                    let h = crate::sistema::humano;
                    return Err(falha(ex::CodigoErro::SemMemoria, format!("o {} usa {} de RAM e há {} livres: feche programas e tente de novo", m.nome, h(m.uso.ram), h(livre))).com_motivo("sem_memoria"));
                }
                Ok(())
            };
            // sem reserva de outro programa, tudo segue como antes: o Windows pagina
            if !nivel::quem_reservou().is_empty() {
                nivel::esperar_memoria(&|| cancelada.load(Ordering::Relaxed), &|_| {}, livre)?;
            }
            let abrir = || {
                let arquivo = self.arquivo(m);
                conferir_hash(&arquivo, m.sha256)?;
                fala::Modelo::abrir(&arquivo)
            };
            let modelo = abrir().map_err(|e| falha(ex::CodigoErro::ModeloIndisponivel, e))?;
            *c = Some(Carregado { nome: m.nome, modelo, usado: Instant::now() });
            *self.nome_carregado.lock().unwrap() = m.nome;
            self.descarregar_quando_parar();
        }
        Ok(c.as_mut().expect("carregado acima"))
    }

    /// Transcreve um trecho (bloqueia: chame fora das threads do gRPC). `cancelada` para no meio.
    pub fn transcrever(self: &Arc<Self>, p: &ex::PedidoTranscrever, cancelada: &AtomicBool) -> Result<ex::Transcricao, Falha> {
        let inicio = Instant::now();
        let m = achar(&p.modelo)?;
        let idioma = if p.idioma.is_empty() { "pt" } else { &p.idioma };
        if !fala::idioma_valido(idioma) {
            return Err(falha(ex::CodigoErro::PedidoInvalido, format!("idioma desconhecido: {idioma}")));
        }
        let audio = p.audio.as_ref().and_then(|a| a.dados.as_ref()).ok_or_else(|| falha(ex::CodigoErro::PedidoInvalido, "mande o áudio"))?;
        let amostras = amostras(audio).map_err(|e| falha(ex::CodigoErro::MidiaInvalida, e))?;
        let duracao_ms = (amostras.len() as u64 * 1000 / fala::TAXA as u64) as u32;
        // silêncio digital: nem acorda o Whisper, que inventaria um texto
        let energia = amostras.iter().map(|v| v * v).sum::<f32>() / amostras.len().max(1) as f32;
        if energia < 1e-7 {
            return Ok(ex::Transcricao { descartada: "vazia".into(), duracao_ms, modelo: m.nome.into(), ..Default::default() });
        }
        let mut c = self.carregado.lock().unwrap();
        if cancelada.load(Ordering::Relaxed) {
            return Err(falha(ex::CodigoErro::Cancelado, "cancelada"));
        }
        let carregado = self.garantir(&mut c, m, cancelada)?;
        // no máximo 8 threads, para sobrar processador para o jogo
        let threads = (crate::sistema::nucleos_fisicos() / 2).clamp(2, 8);
        let t = carregado.modelo.transcrever(&amostras, idioma, &p.vocabulario, threads, cancelada).map_err(|e| {
            falha(if cancelada.load(Ordering::Relaxed) { ex::CodigoErro::Cancelado } else { ex::CodigoErro::PedidoInvalido }, e)
        })?;
        carregado.usado = Instant::now();
        drop(c);
        let descartada = fala::motivo_para_descartar(&t).unwrap_or_default();
        let ms = inicio.elapsed().as_secs_f64() * 1e3;
        // só números: o que foi dito não entra no registro
        self.registro.publicar(json!({ "tipo": "fala", "acao": "transcricao", "modelo": m.nome, "duracao_ms": duracao_ms, "ms": ms, "descartada": descartada }));
        Ok(ex::Transcricao {
            texto: t.texto,
            confianca: t.confianca,
            sem_fala: t.sem_fala,
            idioma: t.idioma,
            descartada: descartada.into(),
            duracao_ms,
            ms,
            modelo: m.nome.into(),
        })
    }

    /// Uma vigia por carga: some junto com o modelo.
    fn descarregar_quando_parar(self: &Arc<Self>) {
        let eu = Arc::downgrade(self);
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_secs(30));
                let Some(eu) = eu.upgrade() else { return };
                let mut c = eu.carregado.lock().unwrap();
                match c.as_ref() {
                    Some(x) if x.usado.elapsed() < PARADO || *eu.fixo.lock().unwrap() == x.nome => {}
                    _ => {
                        *c = None;
                        *eu.nome_carregado.lock().unwrap() = "";
                        return;
                    }
                }
            }
        });
    }
}

/// O áudio do pedido em mono, 16 kHz, f32.
fn amostras(dados: &ex::audio::Dados) -> Result<Vec<f32>, String> {
    let (taxa, mono) = em_mono(match dados {
        ex::audio::Dados::Pcm(p) => (p.taxa, p.canais as usize, p.formato(), p.dados.as_slice()),
        ex::audio::Dados::Wav(w) => ler_wav(w).ok_or(WAV_INVALIDO)?,
    })?;
    if mono.len() as u64 > taxa as u64 * fala::MAX_SEGUNDOS as u64 {
        return Err(format!("trecho longo demais: até {} s por pedido", fala::MAX_SEGUNDOS));
    }
    Ok(if taxa == fala::TAXA { mono } else { reamostrar(&mono, taxa, fala::TAXA) })
}

const WAV_INVALIDO: &str = "WAV inválido: use PCM de 16 bits ou f32";

/// Um WAV inteiro em mono, na taxa dele.
pub(crate) fn ler_wav_mono(wav: &[u8]) -> Result<(u32, Vec<f32>), String> {
    em_mono(ler_wav(wav).ok_or(WAV_INVALIDO)?)
}

fn em_mono((taxa, canais, formato, bytes): (u32, usize, ex::FormatoAmostra, &[u8])) -> Result<(u32, Vec<f32>), String> {
    if !(8_000..=192_000).contains(&taxa) || !(1..=8).contains(&canais) {
        return Err(format!("áudio com {taxa} Hz e {canais} canais: use 8 a 192 kHz e 1 a 8 canais"));
    }
    let cru: Vec<f32> = match formato {
        ex::FormatoAmostra::S16le => bytes.as_chunks().0.iter().map(|b| i16::from_le_bytes(*b) as f32 / 32768.0).collect(),
        ex::FormatoAmostra::F32le => bytes.as_chunks().0.iter().map(|b| f32::from_le_bytes(*b)).collect(),
        ex::FormatoAmostra::Desconhecido => return Err("diga o formato das amostras".into()),
    };
    let mono = cru.chunks_exact(canais).map(|q| q.iter().map(|v| if v.is_finite() { *v } else { 0.0 }).sum::<f32>() / canais as f32).collect();
    Ok((taxa, mono))
}

/// Muda a taxa por sinc com janela, sem o chiado da interpolação linear.
pub(crate) fn reamostrar(x: &[f32], de: u32, para: u32) -> Vec<f32> {
    use std::f64::consts::PI;
    let passo = de as f64 / para as f64;
    let corte = (1.0 / passo).min(1.0) * 0.92;
    let meia = (12.0 / corte).ceil();
    let n = (x.len() as f64 / passo) as usize;
    (0..n)
        .map(|i| {
            let centro = i as f64 * passo;
            let (a, b) = ((centro - meia).ceil().max(0.0) as usize, ((centro + meia) as usize).min(x.len() - 1));
            let (mut soma, mut peso) = (0.0, 0.0);
            for (j, v) in x.iter().enumerate().take(b + 1).skip(a) {
                let d = j as f64 - centro;
                let s = if d.abs() < 1e-9 { 1.0 } else { (PI * d * corte).sin() / (PI * d * corte) };
                let w = s * (0.5 + 0.5 * (PI * d / (meia + 1.0)).cos());
                soma += *v as f64 * w;
                peso += w;
            }
            (soma / peso) as f32
        })
        .collect()
}

fn ler_wav(b: &[u8]) -> Option<(u32, usize, ex::FormatoAmostra, &[u8])> {
    let u16_em = |i: usize| Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?));
    let u32_em = |i: usize| Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?));
    if b.get(..4)? != b"RIFF" || b.get(8..12)? != b"WAVE" {
        return None;
    }
    let (mut i, mut formato) = (12usize, None);
    loop {
        let (id, n) = (b.get(i..i + 4)?, u32_em(i + 4)? as usize);
        let corpo = i + 8;
        if id == b"fmt " {
            let f = match (u16_em(corpo)?, u16_em(corpo + 14)?) {
                (1 | 0xFFFE, 16) => ex::FormatoAmostra::S16le,
                (3 | 0xFFFE, 32) => ex::FormatoAmostra::F32le,
                _ => return None,
            };
            formato = Some((u32_em(corpo + 4)?, u16_em(corpo + 2)? as usize, f));
        } else if id == b"data" {
            let (taxa, canais, f) = formato?;
            return Some((taxa, canais, f, &b[corpo..corpo.saturating_add(n).min(b.len())]));
        }
        i = corpo.checked_add(n)?.checked_add(n & 1)?;
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn pcm(taxa: u32, canais: u32, segundos: f32) -> ex::audio::Dados {
        let n = (taxa as f32 * segundos) as usize;
        let dados = (0..n)
            .flat_map(|i| {
                let v = ((i as f32 * 440.0 * std::f32::consts::TAU / taxa as f32).sin() * 16_000.0) as i16;
                std::iter::repeat_n(v.to_le_bytes(), canais as usize).flatten()
            })
            .collect();
        ex::audio::Dados::Pcm(ex::Pcm { taxa, canais, formato: ex::FormatoAmostra::S16le as i32, dados })
    }

    #[test]
    fn aceita_qualquer_taxa_e_recusa_o_que_nao_da() {
        for (taxa, canais) in [(16_000, 1), (48_000, 2), (44_100, 2), (8_000, 1)] {
            let x = amostras(&pcm(taxa, canais, 1.0)).unwrap();
            assert!((x.len() as i64 - 16_000).abs() < 5, "{taxa}: {}", x.len());
            let rms = (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt();
            assert!((rms - 0.345).abs() < 0.01, "{taxa}: {rms}");
        }
        assert!(amostras(&pcm(16_000, 1, 40.0)).unwrap_err().contains("longo"));
        assert!(amostras(&ex::audio::Dados::Wav(b"nada".to_vec())).is_err());
    }

    #[test]
    fn sem_modelo_avisa_e_nao_baixa_sozinho() {
        let pasta = std::env::temp_dir().join(format!("motor-fala-{}", std::process::id()));
        let f = Fala::abrir(&pasta, Arc::new(Registro::novo(pasta.join("registros"))));
        let pedido = |audio| ex::PedidoTranscrever { audio: Some(ex::Audio { dados: Some(audio) }), ..Default::default() };
        let nao = AtomicBool::new(false);
        let e = f.transcrever(&pedido(pcm(16_000, 1, 1.0)), &nao).unwrap_err();
        assert_eq!(e.motivo, "modelo_ausente");
        // silêncio nem procura o modelo
        let mudo = ex::audio::Dados::Pcm(ex::Pcm { taxa: 16_000, canais: 1, formato: ex::FormatoAmostra::S16le as i32, dados: vec![0; 32_000] });
        assert_eq!(f.transcrever(&pedido(mudo), &nao).unwrap().descartada, "vazia");
        let s = f.estado();
        assert!(s.modelos.iter().all(|m| !m.baixado && !m.baixando && !m.carregado));
        assert!(!pasta.join("fala").exists(), "perguntar e transcrever não criam nada no disco");
        // arquivo do tamanho certo mas corrompido: recusa antes de abrir
        std::fs::create_dir_all(pasta.join("fala")).unwrap();
        std::fs::File::create(pasta.join("fala/whisper-base.bin")).unwrap().set_len(MODELOS[1].bytes).unwrap();
        let mut p = pedido(pcm(16_000, 1, 1.0));
        p.modelo = "whisper-base".into();
        assert!(f.transcrever(&p, &nao).unwrap_err().mensagem.contains("não confere"));
        if fala::cpu_serve() {
            // carregar antes de usar passa pelas mesmas conferências
            assert_eq!(f.carregar("whisper-small").unwrap_err().motivo, "modelo_ausente");
            assert!(f.carregar("whisper-base").unwrap_err().mensagem.contains("não confere"));
            assert_eq!(f.carregado().ram, 0);
        }
        let _ = std::fs::remove_dir_all(&pasta);
    }
}
