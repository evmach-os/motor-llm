//! O motor de voz deste computador: VoxCPM2 pelo audio.cpp, num processo à parte que o motor abre na primeira fala, usa por
//! HTTP em 127.0.0.1 e fecha depois de um tempo parado. O filho entra num *job*: se o motor cair, ele sai junto.
//!
//! - Uma fala por vez. Fechar o pedido derruba a conexão, e o programa para de gerar.
//! - A qualidade é decidida ao abrir e vale até fechar: a voz não muda no meio da sessão.
//! - A gravação de referência vai sempre em 16 kHz, convertida aqui: a conversão do programa é linear e chia.
//! - O texto da fala vai no pedido HTTP, e só. O programa roda sem registro.

use super::pacote::{self, Arquivo, EXECUTAVEL};
use super::{Fala, MotorDeVoz, Pedaco, cancelada, indisponivel};
use crate::cadastro;
use crate::fala::{ler_wav_mono, reamostrar};
use crate::nivel::{self, Cabe, Conta, Uso};
use crate::registro::Registro;
use crate::saida::Falha;
use crate::sistema;
use crate::trabalho::Trabalho;
use protocolo::externo as ex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeSet, VecDeque};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};

/// Um modelo do catálogo. Os dois usam o mesmo programa e fazem as mesmas coisas.
pub struct Modelo {
    pub nome: &'static str,
    descricao: &'static str,
    pesos: &'static Arquivo,
    /// medido em 22/12/2026 (docs/VOZ.md): VRAM numa RTX 3080 Ti; RAM, o pico em uso pelo processo
    pub uso: Uso,
    /// reserva só o preciso para gravações até aqui, em amostras de 16 kHz: baixa o pico de VRAM
    referencia_ate: Option<usize>,
}

/// Nível médio: pesos de 8 bits.
pub const Q8: Modelo = Modelo {
    nome: "voxcpm2",
    descricao: "VoxCPM2: imita as gravações da voz, uma por emoção, em português do Brasil. Roda na placa NVIDIA, num programa à parte.",
    pesos: &pacote::Q8,
    uso: Uso { vram: 3687 << 20, ram: 3687 << 20, medido: true },
    referencia_ate: None,
};

/// Nível baixo: pesos de 4 bits.
pub const Q4: Modelo = Modelo {
    nome: "voxcpm2-leve",
    descricao: "VoxCPM2 mais leve (4 bits): faz o mesmo que o voxcpm2 com menos memória e um pouco menos de fidelidade.",
    pesos: &pacote::Q4,
    uso: Uso { vram: 2505 << 20, ram: 2490 << 20, medido: true },
    // 11,5 s. Outros valores falham (200000 devolve áudio vazio): não troque sem medir
    referencia_ate: Some(184_320),
};

impl Modelo {
    pub fn bytes_dos_pesos(&self) -> u64 {
        self.pesos.bytes
    }

    /// Um VoxCPM2 que a pessoa adicionou.
    fn do_cadastro(a: &cadastro::Adicionado) -> Option<&'static Self> {
        use cadastro::preso;
        let p = a.partes.first()?;
        let pesos = Arquivo { nome: preso(&a.lugar(p)), url: preso(&p.url), bytes: p.bytes, sha256: preso(&p.sha256) };
        let b = if a.base == Q4.nome { &Q4 } else { &Q8 };
        Some(Box::leak(Box::new(Self {
            nome: preso(&a.id),
            descricao: preso(&a.descricao()),
            pesos: Box::leak(Box::new(pesos)),
            uso: a.uso(),
            referencia_ate: b.referencia_ate,
        })))
    }
}

const TAXA_REFERENCIA: u32 = 16_000;
/// O modelo gera de 0,16 em 0,16 s.
const SEGUNDOS_POR_TOKEN: f64 = 0.16;
/// Uma fala comum leva uns 0,066 s por letra.
const SEGUNDOS_POR_LETRA: f64 = 0.066;
/// "Com folga": até aqui, a Qualidade acompanha a fala.
const FOLGA: f64 = 0.6;
const FRASE_DE_TESTE: &str = "Só um instante, eu já estou chegando.";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Qualidade {
    /// mede ao abrir e escolhe
    #[default]
    Automatico,
    Rapido,
    Qualidade,
}

impl Qualidade {
    fn passos(self) -> Option<u32> {
        match self {
            Qualidade::Automatico => None,
            Qualidade::Rapido => Some(RAPIDO),
            Qualidade::Qualidade => Some(BOM),
        }
    }
}

const RAPIDO: u32 = 10;
const BOM: u32 = 25;

/// `dados\voz\local.json`.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ConfigLocal {
    pub qualidade: Qualidade,
    /// no lugar do audio.cpp: outro programa que aceite os mesmos argumentos (só pelo arquivo, nunca pela tela)
    pub comando: Vec<String>,
}

/// Os tempos, para os testes não esperarem.
#[derive(Clone, Copy)]
pub struct Tempos {
    pub abrir: Duration,
    /// sem nenhum áudio novo
    pub silencio: Duration,
    /// parado, solta a memória
    pub parado: Duration,
}

const TEMPOS: Tempos = Tempos { abrir: Duration::from_secs(90), silencio: Duration::from_secs(60), parado: Duration::from_secs(600) };

#[derive(Default, Clone)]
struct Baixando {
    feitos: u64,
    etapa: String,
    erro: String,
    andando: bool,
    sinal: Arc<AtomicBool>,
}

struct Aberto {
    filho: Child,
    _trabalho: Trabalho,
    porta: u16,
    passos: u32,
    /// segundos para gerar um segundo de áudio
    fator: f64,
    /// as gravações que o programa já tem prontas
    aquecidas: BTreeSet<PathBuf>,
    /// a maior gravação que ele aceita, em amostras de 16 kHz
    cabe: usize,
    /// as últimas linhas do programa, para explicar uma queda
    saida: Arc<Mutex<VecDeque<String>>>,
    usado: Instant,
}

impl Drop for Aberto {
    fn drop(&mut self) {
        // só o nosso filho, pela alça dele
        let _ = self.filho.kill();
        let _ = self.filho.wait();
    }
}

/// O que a tela mostra sem esperar a fala terminar.
#[derive(Clone, Default)]
struct Visto {
    aberto: bool,
    dispositivo: String,
    passos: u32,
    fator: f64,
    abrindo: bool,
    erro: String,
}

pub struct VoxCpm {
    modelo: &'static Modelo,
    eu: Weak<VoxCpm>,
    /// os outros modelos: só um fica aberto, e só um baixa por vez
    outros: Mutex<Vec<Weak<VoxCpm>>>,
    pasta: PathBuf,
    registro: Arc<Registro>,
    tempos: Tempos,
    baixando: Mutex<Baixando>,
    processo: Mutex<Option<Aberto>>,
    visto: Mutex<Visto>,
    /// falas à espera: o aquecimento cede a vez
    esperando: AtomicUsize,
    /// pré-carregado: não sai por ficar parado
    fixo: AtomicBool,
    conferido: AtomicBool,
}

fn interno(m: impl Into<String>) -> Falha {
    Falha::nova(ex::CodigoErro::Interno, m)
}

/// Quanto áudio juntar antes de entregar, para quem toca não ficar sem som: 0 se a placa acompanha.
fn adiantamento(letras: usize, fator: f64) -> f64 {
    if fator <= 0.9 { 0.0 } else { letras as f64 * SEGUNDOS_POR_LETRA * (1.0 - 1.0 / fator).max(0.0) * 1.15 + 0.3 }
}

/// Uma geração desembestada para aqui: umas quatro vezes a duração normal.
fn limite_de_tokens(letras: usize) -> u32 {
    ((4.0 + letras as f64 * SEGUNDOS_POR_LETRA * 4.0) / SEGUNDOS_POR_TOKEN).ceil() as u32
}

/// Os passos, pelo que a placa levou com 25.
fn escolher_passos(fator_com_25: f64) -> u32 {
    if fator_com_25 <= FOLGA { BOM } else { RAPIDO }
}

/// O tamanho em 16 kHz de uma gravação salva. Só pelo cabeçalho: roda a cada fala.
fn amostras(p: &Path) -> usize {
    let mut c = [0u8; 44];
    let Ok(mut f) = std::fs::File::open(p) else { return 0 };
    let (Ok(()), Ok(m)) = (f.read_exact(&mut c), f.metadata()) else { return 0 };
    let bytes_por_segundo = u64::from(u32::from_le_bytes([c[28], c[29], c[30], c[31]])).max(1);
    (m.len().saturating_sub(44) * u64::from(TAXA_REFERENCIA)).div_ceil(bytes_por_segundo) as usize
}

/// Uma gravação só por fala: a de duração mais próxima de 10 s.
fn melhor<'a>(l: &[(PathBuf, &'a str)]) -> Option<(PathBuf, &'a str)> {
    let longe = |p: &Path| (amostras(p) as f64 / f64::from(TAXA_REFERENCIA) - 10.0).abs();
    // uma que só repete a mesma frase faz a voz falar mais uma: fica por último
    let repete = |t: &str| super::importar::repete_demais(t);
    l.iter().min_by(|a, b| repete(a.1).cmp(&repete(b.1)).then(longe(&a.0).total_cmp(&longe(&b.0)))).cloned()
}

impl VoxCpm {
    /// Os modelos do catálogo, do menor para o maior, já sabendo um do outro.
    pub fn abrir(dados: &Path, registro: &Arc<Registro>) -> Vec<Arc<Self>> {
        let bom = Self::com_tempos(&Q8, dados, registro.clone(), TEMPOS);
        let leve = Self::com_tempos(&Q4, dados, registro.clone(), TEMPOS);
        let l = vec![leve, bom];
        Self::apresentar(&l);
        l
    }

    /// Um que a pessoa adicionou. Quem chama o apresenta aos outros.
    pub fn adicionado(a: &cadastro::Adicionado, dados: &Path, registro: &Arc<Registro>) -> Option<Arc<Self>> {
        Modelo::do_cadastro(a).map(|m| Self::com_tempos(m, dados, registro.clone(), TEMPOS))
    }

    /// Cada um passa a saber de todos os outros.
    pub fn apresentar(l: &[Arc<Self>]) {
        for a in l {
            *a.outros.lock().unwrap() = l.iter().filter(|b| !Arc::ptr_eq(a, b)).map(Arc::downgrade).collect();
        }
    }

    fn outros(&self) -> Vec<Arc<Self>> {
        self.outros.lock().unwrap().iter().filter_map(Weak::upgrade).collect()
    }

    pub fn com_tempos(modelo: &'static Modelo, dados: &Path, registro: Arc<Registro>, tempos: Tempos) -> Arc<Self> {
        let pasta = dados.join("voz");
        // cópias em 16 kHz de uma execução anterior
        let _ = std::fs::remove_dir_all(pasta.join("trabalho").join(modelo.nome));
        Arc::new_cyclic(|eu| Self {
            modelo,
            outros: Mutex::default(),
            eu: eu.clone(),
            pasta,
            registro,
            tempos,
            baixando: Mutex::default(),
            processo: Mutex::default(),
            visto: Mutex::default(),
            esperando: AtomicUsize::new(0),
            fixo: AtomicBool::new(false),
            conferido: AtomicBool::new(false),
        })
    }

    pub(crate) fn fixar(&self, sim: bool) {
        self.fixo.store(sim, Ordering::Relaxed);
    }

    fn modelos(&self) -> PathBuf {
        self.pasta.join("modelos")
    }

    fn pesos(&self) -> PathBuf {
        self.modelos().join(self.modelo.pesos.nome)
    }

    /// Dos dois modelos, e do som.
    fn programa(&self) -> PathBuf {
        self.modelos().join("programa")
    }

    fn trabalho(&self) -> PathBuf {
        self.pasta.join("trabalho").join(self.modelo.nome)
    }

    fn arquivos(&self) -> [&'static Arquivo; 3] {
        [&pacote::AUDIO_CPP, &pacote::CUDA, self.modelo.pesos]
    }

    pub fn config(&self) -> ConfigLocal {
        std::fs::read(self.pasta.join("local.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    /// A escolha nova vale na próxima abertura: o programa é fechado agora.
    pub fn gravar_qualidade(&self, qualidade: Qualidade) -> Result<(), String> {
        let c = ConfigLocal { qualidade, ..self.config() };
        std::fs::create_dir_all(&self.pasta)
            .and_then(|()| std::fs::write(self.pasta.join("local.json"), serde_json::to_vec_pretty(&c).unwrap_or_default()))
            .map_err(|e| format!("não deu para gravar a escolha: {e}"))?;
        self.soltar();
        self.outros().iter().for_each(|o| o.soltar());
        Ok(())
    }

    // ─── baixar e remover ────────────────────────────────────────────────────────────────────────

    fn tem(&self, a: &Arquivo) -> bool {
        if a.nome == self.modelo.pesos.nome {
            pacote::do_tamanho(&self.pesos(), a.bytes)
        } else {
            pacote::pacote_aberto(a, &self.programa())
        }
    }

    pub fn baixado(&self) -> bool {
        self.arquivos().iter().all(|a| self.tem(a))
    }

    /// Começa, ou continua de onde parou, em segundo plano.
    pub fn baixar(&self) -> Result<(), String> {
        if self.baixado() {
            return Ok(());
        }
        if self.outros().iter().any(|o| o.baixando.lock().unwrap().andando) {
            return Err("outro modelo de voz está baixando: espere terminar".into());
        }
        let pasta = self.modelos();
        std::fs::create_dir_all(&pasta).map_err(|e| format!("não deu para criar {}: {e}", pasta.display()))?;
        let falta: u64 = self.arquivos().iter().filter(|a| !self.tem(a)).map(|a| a.bytes).sum();
        let ja: u64 = self.arquivos().iter().filter(|a| !self.tem(a)).map(|a| pacote::ja_veio(&self.novo(a))).sum();
        let precisa = falta.saturating_sub(ja)
            + if pacote::programa_inteiro(&self.programa()) { 0 } else { pacote::bytes_do_programa() }
            + (512 << 20);
        if let Some(livre) = pacote::espaco_livre(&pasta)
            && livre < precisa
        {
            return Err(format!("falta espaço no disco: precisa de {} livres e há {}", sistema::humano(precisa), sistema::humano(livre)));
        }
        let sinal = Arc::new(AtomicBool::new(false));
        {
            let mut b = self.baixando.lock().unwrap();
            if b.andando {
                return Ok(());
            }
            *b = Baixando { andando: true, sinal: sinal.clone(), ..Default::default() };
        }
        let Some(eu) = self.eu.upgrade() else { return Err("o motor está fechando".into()) };
        std::thread::spawn(move || {
            let r = eu.baixar_tudo(&sinal);
            let mut b = eu.baixando.lock().unwrap();
            (b.andando, b.etapa) = (false, String::new());
            b.erro = match r {
                Ok(()) => String::new(),
                _ if sinal.load(Ordering::Relaxed) => "cancelado: baixar de novo continua daqui".into(),
                Err(e) => e,
            };
            eu.registro.publicar(json!({ "tipo": "voz", "acao": "download", "modelo": eu.modelo.nome, "erro": b.erro }));
        });
        Ok(())
    }

    pub fn andamento_do_download(&self) -> crate::baixaveis::Andamento {
        let b = self.baixando.lock().unwrap().clone();
        crate::baixaveis::Andamento { andando: b.andando, feitos: b.feitos, total: self.bytes_do_download(), etapa: b.etapa, erro: b.erro }
    }

    pub fn bytes_do_download(&self) -> u64 {
        self.arquivos().iter().map(|a| a.bytes).sum()
    }

    pub fn cancelar_download(&self) {
        self.baixando.lock().unwrap().sinal.store(true, Ordering::Relaxed);
    }

    fn novo(&self, a: &Arquivo) -> PathBuf {
        self.modelos().join(format!("{}.novo", a.nome))
    }

    fn baixar_tudo(&self, sinal: &AtomicBool) -> Result<(), String> {
        let andar = |feitos: u64, etapa: &str| {
            let mut b = self.baixando.lock().unwrap();
            (b.feitos, b.etapa) = (feitos, etapa.into());
        };
        let mut base = 0;
        for a in self.arquivos() {
            let mut deste = |f: u64, etapa: &str| andar(base + f, etapa);
            if a.nome != self.modelo.pesos.nome {
                pacote::baixar_pacote(a, &self.modelos(), &self.programa(), sinal, &mut deste)?;
            } else if !self.tem(a) {
                let novo = self.novo(a);
                std::fs::create_dir_all(novo.parent().unwrap_or(&self.pasta)).map_err(|e| format!("disco: {e}"))?;
                pacote::baixar_conferido(a, &novo, sinal, &mut deste)?;
                std::fs::rename(&novo, self.pesos()).map_err(|e| format!("disco: {e}"))?;
            }
            base += a.bytes;
        }
        if self.baixado() { Ok(()) } else { Err("o pacote de voz veio incompleto: baixe de novo".into()) }
    }

    /// Fecha o programa e apaga os pesos; o programa sai junto quando o outro modelo não precisa dele. As vozes ficam.
    pub fn remover(&self) -> Result<(), String> {
        if self.baixando.lock().unwrap().andando {
            return Err("o modelo de voz está baixando: cancele antes de remover".into());
        }
        let mut p = self.processo.try_lock().map_err(|_| "há uma fala em andamento: espere terminar")?;
        *p = None;
        self.fechou("");
        // o apontado é da pessoa: nunca sai do disco
        if !Path::new(self.modelo.pesos.nome).is_absolute() {
            let novo = self.novo(self.modelo.pesos);
            for p in [self.pesos(), pacote::parcial(&novo), novo] {
                cadastro::apagar_arquivo(&p)?;
            }
            cadastro::apagar_se_vazia(&self.modelos().join(self.modelo.nome));
        }
        // a música e os efeitos rodam no mesmo programa
        let do_som = self.pasta.parent().is_some_and(|d| pacote::tem_arquivos(&d.join("som").join("modelos"))) || cadastro::ha_apontado(&["musica", "efeito"], "");
        if !do_som && !self.outros().iter().any(|o| o.baixado() || o.baixando.lock().unwrap().andando || o.pesos().exists()) {
            pacote::remover_programa(&self.modelos())?;
        }
        *self.baixando.lock().unwrap() = Baixando::default();
        self.conferido.store(false, Ordering::Relaxed);
        Ok(())
    }

    // ─── o processo ──────────────────────────────────────────────────────────────────────────────

    fn fechou(&self, erro: &str) {
        let mut v = self.visto.lock().unwrap();
        (v.aberto, v.abrindo, v.erro) = (false, false, erro.into());
    }

    /// Fecha e devolve a memória; com uma fala em andamento, ela termina antes.
    pub fn soltar(&self) {
        *self.processo.lock().unwrap() = None;
        self.fechou("");
        let _ = std::fs::remove_dir_all(self.trabalho());
    }

    /// Fecha só se nenhuma fala está em andamento; `false` = está falando (ao terminar, ele sai: `sair_se_pedido`).
    pub fn soltar_se_parado(&self) -> bool {
        let Ok(mut p) = self.processo.try_lock() else { return false };
        *p = None;
        self.fechou("");
        true
    }

    /// Um jogo espera a memória que este programa ocupa: com a fala entregue, ele fecha.
    fn sair_se_pedido(&self, p: &mut Option<Aberto>) -> bool {
        let sai = nivel::reserva_esperando();
        if sai {
            *p = None;
            self.fechou("");
        }
        sai
    }

    /// A placa: a que ele já usa, ou a com mais VRAM livre.
    fn placa(&self) -> Option<sistema::Placa> {
        nivel::placas().into_iter().max_by_key(|p| p.vram_livre)
    }

    fn falta_memoria(&self) -> Option<String> {
        let (dispositivo, uso) = (self.dispositivo(), self.modelo.uso);
        // outro modelo aberto sai antes deste entrar
        let sai = self.outros().iter().filter(|o| o.carregado() && o.dispositivo() == dispositivo).fold(Uso::default(), |s, o| s + o.modelo.uso);
        let conta = Conta::agora(&dispositivo, &sai, &Uso::default());
        (conta.cabe(&uso, false) != Cabe::Agora).then(|| {
            let h = sistema::humano;
            format!(
                "falta memória: ele usa {} de VRAM e {} de RAM, e agora dá para usar {} e {}",
                h(uso.vram),
                h(uso.ram),
                h(conta.vram.sobra),
                h(conta.ram.sobra)
            )
        })
    }

    /// `maior`: a maior gravação desta voz, em amostras de 16 kHz.
    fn subir(&self, maior: usize) -> Result<Aberto, Falha> {
        let cfg = self.config();
        let mut cmd = if let Some((programa, args)) = cfg.comando.split_first() {
            let mut c = Command::new(programa);
            c.args(args);
            c
        } else {
            let placa = self.placa().ok_or_else(|| indisponivel("a voz local precisa de uma placa NVIDIA"))?;
            if let Some(m) = self.falta_memoria() {
                return Err(indisponivel(m));
            }
            self.outros().iter().filter(|o| o.carregado()).for_each(|o| o.soltar());
            // uma vez por execução do motor: são 1,1 GB
            if !self.conferido.load(Ordering::Relaxed) {
                let ruins = pacote::alterados(&self.programa());
                if !ruins.is_empty() {
                    return Err(indisponivel(format!(
                        "o programa de voz foi alterado ou está incompleto ({}): remova e baixe de novo",
                        ruins.join(", ")
                    )));
                }
                self.conferido.store(true, Ordering::Relaxed);
            }
            let mut c = Command::new(self.programa().join(EXECUTAVEL));
            // só a placa escolhida existe para o filho
            c.env("CUDA_DEVICE_ORDER", "PCI_BUS_ID").env("CUDA_VISIBLE_DEVICES", placa.indice.to_string());
            c
        };
        let porta = std::net::TcpListener::bind(("127.0.0.1", 0))
            .and_then(|l| l.local_addr())
            .map_err(|e| interno(format!("sem porta livre: {e}")))?
            .port();
        let trabalho = self.trabalho();
        std::fs::create_dir_all(&trabalho).map_err(|e| interno(format!("disco: {e}")))?;
        let pesos = cadastro::argumento("../../modelos/", self.modelo.pesos.nome);
        let threads = (sistema::nucleos_fisicos() / 4).clamp(2, 4).to_string();
        // uma gravação maior que a reserva voltaria vazia: sem limite, então
        let limite = self.modelo.referencia_ate.filter(|n| maior <= *n);
        // caminhos relativos: o programa não abre nomes com letras fora da página de código do Windows
        cmd.current_dir(&trabalho)
            .args(["--host", "127.0.0.1", "--port", &porta.to_string(), "--backend", "cuda", "--device", "0", "--threads", &threads])
            .args(["--model", &pesos, "--family", "voxcpm2", "--model-id", "voz", "--task", "tts", "--mode", "streaming", "--no-ui"])
            .args(["--session-option", "voxcpm2.prompt_cache_slots=8", "--min-free-memory-mb", "512"])
            .args(limite.iter().flat_map(|n| ["--session-option".to_string(), format!("voxcpm2.audiovae_encoder_sample_capacity={n}")]))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // sem janela
        }
        let mut filho = cmd.spawn().map_err(|e| interno(format!("o programa de voz não abriu: {e}")))?;
        let Some(job) = Trabalho::com(&filho) else {
            let _ = filho.kill();
            let _ = filho.wait();
            return Err(interno("o Windows não deixou ligar o programa de voz ao motor"));
        };
        let saida = Arc::new(Mutex::new(VecDeque::new()));
        if let Some(e) = filho.stderr.take() {
            let saida = saida.clone();
            std::thread::spawn(move || {
                for l in BufReader::new(e).split(b'\n').map_while(Result::ok) {
                    let mut s = saida.lock().unwrap();
                    s.push_back(String::from_utf8_lossy(&l).trim().chars().take(200).collect());
                    if s.len() > 20 {
                        s.pop_front();
                    }
                }
            });
        }
        let mut a = Aberto {
            filho,
            _trabalho: job,
            porta,
            passos: RAPIDO,
            fator: 0.0,
            aquecidas: BTreeSet::new(),
            cabe: limite.unwrap_or(usize::MAX),
            saida,
            usado: Instant::now(),
        };
        let ate = Instant::now() + self.tempos.abrir;
        loop {
            if a.filho.try_wait().ok().flatten().is_some() {
                return Err(indisponivel(format!("o programa de voz fechou ao abrir: {}", explicar(&a))));
            }
            if agente(Duration::from_secs(2)).get(format!("http://127.0.0.1:{porta}/health")).call().is_ok_and(|r| r.status() == 200) {
                return Ok(a);
            }
            if Instant::now() > ate {
                return Err(indisponivel("o programa de voz demorou demais para abrir"));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// Abre se preciso e, ao abrir, decide a qualidade com uma fala curta na voz pedida.
    fn garantir(&self, p: &mut Option<Aberto>, r: &Referencia, f: &Fala, cancelado: &dyn Fn() -> bool) -> Result<(), Falha> {
        let maior = f.referencias.iter().chain(f.outras.iter().flatten()).map(|(p, _)| amostras(p)).max().unwrap_or(0);
        if p.as_mut().is_some_and(|a| maior <= a.cabe && a.filho.try_wait().ok().flatten().is_none()) {
            return Ok(());
        }
        *p = None;
        {
            let mut v = self.visto.lock().unwrap();
            (v.aberto, v.abrindo) = (false, true);
        }
        let t = Instant::now();
        let feito = (|| -> Result<Aberto, Falha> {
            let mut a = self.subir(maior)?;
            let medir = |a: &Aberto, passos: u32| -> Result<f64, Falha> {
                let (t, mut segundos) = (Instant::now(), 0.0);
                let pedido =
                    Pedido { texto: FRASE_DE_TESTE, passos, semente: f.semente, max_tokens: limite_de_tokens(FRASE_DE_TESTE.len()) };
                self.gerar(a, &pedido, r, cancelado, &mut |p| segundos += p.pcm.len() as f64 / 2.0 / f64::from(p.taxa_hz))?;
                Ok(if segundos > 0.0 { t.elapsed().as_secs_f64() / segundos } else { f64::MAX })
            };
            // a primeira prepara a gravação e a placa: não conta
            medir(&a, RAPIDO)?;
            let escolha = self.config().qualidade.passos();
            a.passos = escolha.unwrap_or(RAPIDO);
            a.fator = medir(&a, a.passos)?;
            // se nem com 10 passos sobra folga, com 25 não há o que medir
            if escolha.is_none() && a.fator <= FOLGA {
                let bom = medir(&a, BOM)?;
                a.passos = escolher_passos(bom);
                if a.passos == BOM {
                    a.fator = bom;
                }
            }
            a.aquecidas.insert(r.arquivo.clone());
            a.usado = Instant::now();
            Ok(a)
        })();
        match feito {
            Ok(a) => {
                let dispositivo = self.placa_ou_cpu();
                *self.visto.lock().unwrap() = Visto { aberto: true, dispositivo, passos: a.passos, fator: a.fator, ..Default::default() };
                self.registro.publicar(json!({ "tipo": "voz", "acao": "abriu", "modelo": self.modelo.nome, "passos": a.passos, "s_por_s": a.fator, "ms": t.elapsed().as_secs_f64() * 1e3 }));
                *p = Some(a);
                self.vigiar();
                Ok(())
            }
            Err(e) => {
                self.fechou(if e.codigo == ex::CodigoErro::Cancelado { "" } else { &e.mensagem });
                Err(e)
            }
        }
    }

    fn placa_ou_cpu(&self) -> String {
        self.placa().map_or_else(|| "cpu".into(), |p| format!("gpu:{}", p.indice))
    }

    /// Uma vigia por abertura: fecha o programa depois de um tempo parado.
    fn vigiar(&self) {
        let (eu, parado) = (self.eu.clone(), self.tempos.parado);
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(parado / 10);
                let Some(eu) = eu.upgrade() else { return };
                let Ok(mut p) = eu.processo.try_lock() else { continue };
                let Some(a) = p.as_mut() else { return };
                let venceu = a.usado.elapsed() >= parado && !eu.fixo.load(Ordering::Relaxed);
                if venceu || a.filho.try_wait().ok().flatten().is_some() {
                    *p = None;
                    eu.fechou("");
                    return;
                }
            }
        });
    }

    /// A cópia em 16 kHz, mono, que o programa lê.
    fn preparar(&self, origem: &Path, texto: &str) -> Result<Referencia, Falha> {
        let nome = origem.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let destino = self.trabalho().join(format!("{nome}.wav"));
        if !destino.exists() {
            let ruim = |e: String| interno(format!("a gravação de referência não abre: {e}"));
            let (taxa, x) = ler_wav_mono(&std::fs::read(origem).map_err(|e| ruim(e.to_string()))?).map_err(ruim)?;
            let x = if taxa == TAXA_REFERENCIA { x } else { reamostrar(&x, taxa, TAXA_REFERENCIA) };
            let pcm: Vec<u8> = x.iter().flat_map(|a| ((a.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()).collect();
            std::fs::create_dir_all(self.trabalho())
                .and_then(|()| std::fs::write(&destino, super::wav(TAXA_REFERENCIA, &pcm)))
                .map_err(|e| interno(format!("disco: {e}")))?;
        }
        Ok(Referencia { arquivo: destino, texto: texto.into() })
    }

    /// Um pedido ao programa. Sair daqui derruba a conexão, e ele para de gerar.
    fn gerar(
        &self,
        a: &Aberto,
        q: &Pedido,
        r: &Referencia,
        cancelado: &dyn Fn() -> bool,
        entregar: &mut dyn FnMut(Pedaco),
    ) -> Result<(), Falha> {
        let corpo = json!({
            "model": "voz", "input": q.texto, "voice_ref": r.arquivo.file_name().map(|n| n.to_string_lossy()), "reference_text": r.texto,
            "response_format": "pcm", "stream_format": "audio",
            "options": {
                "ultimate_clone": true, "retry_badcase": false, "num_inference_steps": q.passos, "guidance_scale": 2.0, "seed": q.semente, "max_tokens": q.max_tokens,
            },
        });
        let url = format!("http://127.0.0.1:{}/v1/audio/speech", a.porta);
        enum Veio {
            Audio(u32, Vec<u8>),
            Fim(Result<(), String>),
        }
        let (tx, rx) = mpsc::channel();
        // numa thread: uma leitura parada não pode segurar o cancelamento
        std::thread::spawn(move || {
            let ler = || -> Result<(), String> {
                let mut resp = agente(Duration::from_secs(300))
                    .post(url)
                    .header("Content-Type", "application/json")
                    .send(corpo.to_string())
                    .map_err(|e| e.to_string())?;
                let status = resp.status().as_u16();
                if status != 200 {
                    // a mensagem pode repetir a fala: só o número sai daqui
                    return Err(format!("respondeu {status}"));
                }
                let taxa = resp.headers().get("X-Audio-Sample-Rate").and_then(|v| v.to_str().ok()?.parse().ok()).unwrap_or(48_000);
                let mut corpo = resp.body_mut().as_reader();
                let mut b = vec![0u8; 32 << 10];
                loop {
                    let n = corpo.read(&mut b).map_err(|e| e.to_string())?;
                    // ninguém mais ouve: solta a conexão
                    if n == 0 || tx.send(Veio::Audio(taxa, b[..n].to_vec())).is_err() {
                        return Ok(());
                    }
                }
            };
            let r = ler();
            let _ = tx.send(Veio::Fim(r));
        });
        let limite = f64::from(q.max_tokens) * SEGUNDOS_POR_TOKEN;
        let (mut ultimo, mut segundos) = (Instant::now(), 0.0);
        loop {
            if cancelado() {
                return Err(cancelada());
            }
            match rx.recv_timeout(Duration::from_millis(30)) {
                Ok(Veio::Audio(taxa_hz, pcm)) => {
                    ultimo = Instant::now();
                    segundos += pcm.len() as f64 / 2.0 / f64::from(taxa_hz.max(1));
                    entregar(Pedaco { taxa_hz, pcm });
                    if segundos >= limite - SEGUNDOS_POR_TOKEN / 2.0 {
                        return Err(interno("a fala saiu muito mais longa que o texto e foi cortada"));
                    }
                }
                Ok(Veio::Fim(Err(e))) => {
                    return Err(interno(format!("o programa de voz {e}")).com_motivo(if e.starts_with("respondeu") {
                        ""
                    } else {
                        "conexao"
                    }));
                }
                // ele responde "certo" e vazio quando não consegue gerar
                Ok(Veio::Fim(Ok(()))) if segundos == 0.0 => {
                    return Err(interno("a voz não saiu: o programa de voz devolveu um áudio vazio"));
                }
                Ok(Veio::Fim(Ok(()))) => return Ok(()),
                Err(RecvTimeoutError::Timeout) if ultimo.elapsed() > self.tempos.silencio => {
                    return Err(interno("o programa de voz parou de responder").com_motivo("travou"));
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(interno("o programa de voz parou")),
            }
        }
    }

    /// Espera a vez sem deixar de ouvir o cancelamento.
    fn vez(&self, cancelado: &dyn Fn() -> bool) -> Result<MutexGuard<'_, Option<Aberto>>, Falha> {
        loop {
            if cancelado() {
                return Err(cancelada());
            }
            if let Ok(p) = self.processo.try_lock() {
                return Ok(p);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Prepara as outras emoções da voz depois da primeira fala, para a primeira de cada uma não demorar. Cede a vez.
    fn aquecer(&self, outras: Vec<(PathBuf, String)>, semente: u32) {
        let eu = self.eu.clone();
        std::thread::spawn(move || {
            for (arquivo, texto) in outras {
                let Some(eu) = eu.upgrade() else { return };
                if eu.esperando.load(Ordering::Relaxed) > 0 {
                    return;
                }
                let (Ok(mut p), Ok(r)) = (eu.processo.try_lock(), eu.preparar(&arquivo, &texto)) else { return };
                let Some(a) = p.as_mut() else { return };
                if a.aquecidas.contains(&r.arquivo) {
                    continue;
                }
                let q = Pedido { texto: "Oi.", passos: 1, semente, max_tokens: 4 };
                // bater no limite aqui é o esperado; uma fala de verdade interrompe
                let _ = eu.gerar(a, &q, &r, &|| eu.esperando.load(Ordering::Relaxed) > 0, &mut |_| {});
                a.aquecidas.insert(r.arquivo);
            }
        });
    }

    /// Para a tela.
    pub fn estado(&self) -> Value {
        let (b, v, q) = (self.baixando.lock().unwrap().clone(), self.visto.lock().unwrap().clone(), self.config().qualidade);
        let nome = |p: u32| if p == BOM { "qualidade" } else { "rapido" };
        json!({
            "nome": self.modelo.nome, "descricao": self.modelo.descricao, "nivel": self.modelo.uso.nivel().map(|n| n.nome()), "baixado": self.baixado(), "bytes": self.arquivos().iter().map(|a| a.bytes).sum::<u64>(),
            "baixando": b.andando, "feitos": b.feitos, "etapa": b.etapa, "erro": if b.erro.is_empty() { v.erro } else { b.erro },
            "qualidade": q, "aberto": v.aberto, "abrindo": v.abrindo,
            "em_uso": v.aberto.then(|| nome(v.passos)), "s_por_s": v.aberto.then_some(v.fator),
            "devagar": v.aberto && v.fator > 0.9, "licencas": pacote::LICENCAS,
        })
    }
}

struct Referencia {
    arquivo: PathBuf,
    texto: String,
}

struct Pedido<'a> {
    texto: &'a str,
    passos: u32,
    semente: u32,
    max_tokens: u32,
}

fn agente(prazo: Duration) -> ureq::Agent {
    ureq::Agent::config_builder().http_status_as_error(false).proxy(None).timeout_global(Some(prazo)).build().into()
}

/// Por que o programa caiu, em uma frase.
fn explicar(a: &Aberto) -> String {
    // o fim da saída ainda pode estar chegando
    std::thread::sleep(Duration::from_millis(100));
    let l = a.saida.lock().unwrap();
    let tudo = l.iter().cloned().collect::<Vec<_>>().join("\n").to_lowercase();
    if ["out of memory", "failed to allocate", "bad_alloc", "min-free-memory", "not enough"].iter().any(|m| tudo.contains(m)) {
        return "faltou memória; feche programas que usam a placa".into();
    }
    l.iter().rev().find(|x| !x.is_empty()).cloned().unwrap_or_else(|| "sem explicação".into())
}

impl MotorDeVoz for VoxCpm {
    fn nome(&self) -> &str {
        self.modelo.nome
    }

    fn descricao(&self) -> &str {
        self.modelo.descricao
    }

    fn instalado(&self) -> bool {
        !self.config().comando.is_empty() || self.baixado()
    }

    fn pronto(&self) -> Result<(), String> {
        if !self.config().comando.is_empty() {
            return Ok(());
        }
        if !self.baixado() {
            return Err("não foi baixado: baixe na tela Modelos, aba Áudio".into());
        }
        if self.carregado() {
            return Ok(());
        }
        if self.placa().is_none() {
            return Err("precisa de uma placa NVIDIA".into());
        }
        self.falta_memoria().map_or(Ok(()), Err)
    }

    fn emocoes(&self) -> bool {
        true
    }

    fn uso(&self) -> Uso {
        self.modelo.uso
    }

    fn dispositivo(&self) -> String {
        let v = self.visto.lock().unwrap().clone();
        if v.aberto { v.dispositivo } else { self.placa_ou_cpu() }
    }

    fn carregado(&self) -> bool {
        self.visto.lock().unwrap().aberto
    }

    fn variante(&self) -> u32 {
        let v = self.visto.lock().unwrap().passos;
        self.config().qualidade.passos().unwrap_or(v)
    }

    fn fechar(&self) {
        // com uma fala no meio, quem encerra o programa é o job, quando o motor sair
        if let Ok(mut p) = self.processo.try_lock() {
            *p = None;
            self.fechou("");
        }
    }

    fn carregar(&self, f: &Fala, cancelado: &dyn Fn() -> bool) -> Result<(), Falha> {
        let (origem, dito) = melhor(&f.referencias).ok_or_else(|| indisponivel("a voz não tem gravação de referência"))?;
        let mut p = self.vez(cancelado)?;
        let r = self.preparar(&origem, dito)?;
        self.garantir(&mut p, &r, f, cancelado)?;
        if let Some(a) = p.as_mut() {
            a.usado = Instant::now();
        }
        Ok(())
    }

    fn falar(&self, f: &Fala, cancelado: &dyn Fn() -> bool, entregar: &mut dyn FnMut(Pedaco)) -> Result<(), Falha> {
        let (origem, dito) = melhor(&f.referencias).ok_or_else(|| indisponivel("a voz não tem gravação de referência"))?;
        self.esperando.fetch_add(1, Ordering::SeqCst);
        let vez = self.vez(cancelado);
        self.esperando.fetch_sub(1, Ordering::SeqCst);
        let mut p = vez?;
        let letras = f.texto.chars().count();
        let mut tentou = false;
        loop {
            let r = self.preparar(&origem, dito)?;
            self.garantir(&mut p, &r, f, cancelado)?;
            let Some(a) = p.as_mut() else { return Err(interno("o programa de voz não abriu")) };
            let nova = a.aquecidas.insert(r.arquivo.clone());
            let q = Pedido { texto: f.texto, passos: a.passos, semente: f.semente, max_tokens: limite_de_tokens(letras) };
            // numa placa que não acompanha, segura o começo até dar para tocar sem parar
            let segurar = adiantamento(letras, a.fator);
            let (t, mut segundos, mut entregou) = (Instant::now(), 0.0, false);
            let mut guardados: Vec<Pedaco> = Vec::new();
            let res = self.gerar(a, &q, &r, cancelado, &mut |x| {
                segundos += x.pcm.len() as f64 / 2.0 / f64::from(x.taxa_hz.max(1));
                guardados.push(x);
                if segundos >= segurar {
                    entregou = true;
                    guardados.drain(..).for_each(&mut *entregar);
                }
            });
            a.usado = Instant::now();
            match res {
                Ok(()) => {
                    guardados.into_iter().for_each(&mut *entregar);
                    // falas curtas demais ou com a gravação ainda por preparar não dizem a velocidade
                    if segundos > 1.5 && !nova {
                        a.fator = a.fator * 0.5 + t.elapsed().as_secs_f64() / segundos * 0.5;
                        self.visto.lock().unwrap().fator = a.fator;
                    }
                    let outras: Vec<(PathBuf, String)> =
                        f.outras.iter().filter_map(|l| melhor(l)).map(|(p, t)| (p, t.to_string())).collect();
                    let saiu = self.sair_se_pedido(&mut p);
                    drop(p);
                    if !saiu {
                        self.aquecer(outras, f.semente);
                    }
                    return Ok(());
                }
                Err(e) if e.codigo == ex::CodigoErro::Cancelado => return Err(e),
                Err(e) => {
                    // a conexão cai um instante antes de o Windows dar o processo por encerrado
                    let ate = Instant::now() + Duration::from_millis(if e.motivo == "conexao" { 1000 } else { 0 });
                    let caiu = loop {
                        let saiu = a.filho.try_wait().ok().flatten().is_some();
                        if saiu || Instant::now() >= ate {
                            break saiu;
                        }
                        std::thread::sleep(Duration::from_millis(20));
                    };
                    let explicacao = if caiu { explicar(a) } else { String::new() };
                    if caiu || e.motivo == "travou" {
                        *p = None;
                        self.fechou(&explicacao);
                    }
                    // caiu antes de qualquer som: abre de novo, uma vez
                    if caiu && !entregou && !tentou {
                        tentou = true;
                        continue;
                    }
                    return Err(if caiu { interno(format!("o programa de voz fechou: {explicacao}")) } else { e });
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "local_testes.rs"]
mod testes;
