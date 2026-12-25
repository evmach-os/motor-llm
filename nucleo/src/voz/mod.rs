//! Texto → voz (contrato v6): uma fala por pedido, em pedaços, por um motor local ou por uma API (ElevenLabs, Gemini,
//! Azure). As decisões estão em `docs/VOZ.md`.
//!
//! Regras daqui, e não só da tela:
//! - A voz é sempre a MESMA personagem: um modelo só fala se a voz existe nele. A reserva entra apenas quando o
//!   principal falha ANTES do primeiro pedaço; no meio da fala, o erro aparece e pronto.
//! - Sem o aceite dos modelos online, o texto não sai do computador.
//! - PRIVACIDADE: o texto da fala vive só durante o pedido e no cache em memória. Não vai para o disco, para o registro,
//!   nem para a depuração — nem quando o provedor o repete numa mensagem de erro.
//!
//! ```text
//! mod.rs ── o pedido, a reserva, o cache      vozes.rs ── as vozes salvas e as referências
//! provedores.rs ── o formato de cada API      falso.rs ── motor de mentira, para os testes
//! local.rs ── o VoxCPM2, num processo à parte  pacote.rs ── o que ele baixa
//! importar.rs ── gravações viram referências
//! ```

#[doc(hidden)]
pub mod falso;
pub mod importar;
pub mod local;
pub mod pacote;
pub mod provedores;
#[cfg(test)]
mod testes;
pub mod vozes;

use crate::config::Padrao;
use crate::desempenho::{Desempenho, Medida};
use crate::nivel::{self, Cabe, Candidato, Conta, Nivel, Uso};
use crate::online::chamadas::{self, Chamada, Marco, Medidas};
use crate::online::http::{self, ErroOnline, Modo, Proxima, Sse};
use crate::online::{Online, segredos};
use crate::registro::{Registro, agora_ms};
use crate::saida::Falha;
use protocolo::externo as ex;
use provedores::{FalaOnline, Leitura, ProvedorVoz, VozListada};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};
use vozes::{Voz as VozSalva, Vozes};

pub const MAX_CARACTERES: usize = 600;
/// Contido de propósito: interpretação exagerada soa falsa.
pub const INTENSIDADE_PADRAO: f32 = 0.4;
const MAX_CACHE: usize = 32 << 20;
/// Uma fala maior do que isto (uns 80 s) não vale a memória.
const MAX_NO_CACHE: usize = 4 << 20;
const PEDACO: usize = 32 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Emocao {
    #[default]
    Neutra,
    Alegre,
    Sussurro,
    Raiva,
    Medo,
    Triste,
    Surpresa,
}

pub const EMOCOES: [Emocao; 7] = [Emocao::Neutra, Emocao::Alegre, Emocao::Sussurro, Emocao::Raiva, Emocao::Medo, Emocao::Triste, Emocao::Surpresa];

impl Emocao {
    pub fn nome(self) -> &'static str {
        match self {
            Emocao::Neutra => "neutra",
            Emocao::Alegre => "alegre",
            Emocao::Sussurro => "sussurro",
            Emocao::Raiva => "raiva",
            Emocao::Medo => "medo",
            Emocao::Triste => "triste",
            Emocao::Surpresa => "surpresa",
        }
    }

    /// Vazio = neutra.
    pub fn ler(nome: &str) -> Result<Self, String> {
        if nome.is_empty() {
            return Ok(Emocao::Neutra);
        }
        EMOCOES
            .into_iter()
            .find(|e| e.nome() == nome)
            .ok_or_else(|| format!("emoção desconhecida: \"{nome}\" (use {})", EMOCOES.map(Emocao::nome).join(", ")))
    }
}

// ─── o encaixe dos motores locais ────────────────────────────────────────────────────────────────

/// Uma fala para um motor local.
pub struct Fala<'a> {
    pub texto: &'a str,
    pub idioma: &'a str,
    pub emocao: Emocao,
    /// 0 a 1
    pub intensidade: f32,
    /// a mesma em toda fala desta voz com esta emoção e este modelo
    pub semente: u32,
    /// as gravações a imitar (WAV mono, 16 bits, e o que é dito em cada uma), todas da mesma emoção; vazio = a voz não tem
    pub referencias: Vec<(PathBuf, &'a str)>,
    /// as gravações de cada outra emoção da voz, para o motor já deixar uma pronta
    pub outras: Vec<Vec<(PathBuf, &'a str)>>,
    /// `referencias` são da própria emoção pedida (senão, são da neutra ou da que houver)
    pub referencia_da_emocao: bool,
}

/// Um pedaço de áudio: PCM de 16 bits, mono, little-endian.
pub struct Pedaco {
    pub taxa_hz: u32,
    pub pcm: Vec<u8>,
}

/// Um motor de voz que roda nesta máquina. Para ligar um: implemente e chame [`Voz::encaixar`] no início do motor.
/// Quem implementa cuida da própria memória e da própria fila; `falar` bloqueia e é chamado fora das threads do gRPC.
pub trait MotorDeVoz: Send + Sync {
    /// Sem `:` (é o que separa os modelos online).
    fn nome(&self) -> &str;
    fn descricao(&self) -> &str;
    /// `Err` = por que não fala agora (não baixado, sem memória). Consultado a cada pedido: precisa ser rápido.
    fn pronto(&self) -> Result<(), String>;
    /// Os arquivos dele estão nesta máquina?
    fn instalado(&self) -> bool {
        self.pronto().is_ok()
    }
    /// Muda quando o mesmo pedido passaria a soar diferente (a qualidade): separa as falas no cache.
    fn variante(&self) -> u32 {
        0
    }
    /// Solta a memória, se der agora. O motor está encerrando.
    fn fechar(&self) {}
    /// Interpreta a emoção pedida?
    fn emocoes(&self) -> bool;
    /// O pico de memória falando: dele sai o nível.
    fn uso(&self) -> Uso;
    /// `cpu` ou `gpu:N`
    fn dispositivo(&self) -> String;
    /// Já está na memória?
    fn carregado(&self) -> bool;
    /// Deixa o modelo na memória, pronto para falar com a voz de `f`, sem dizer nada (bloqueia).
    fn carregar(&self, _f: &Fala, _cancelado: &dyn Fn() -> bool) -> Result<(), Falha> {
        Ok(())
    }
    /// Fala, entregando os pedaços assim que ficam prontos. Confira `cancelado` com frequência.
    fn falar(&self, f: &Fala, cancelado: &dyn Fn() -> bool, entregar: &mut dyn FnMut(Pedaco)) -> Result<(), Falha>;
}

fn cabe(m: &dyn MotorDeVoz) -> Cabe {
    Conta::agora(&m.dispositivo(), &Uso::default(), &Uso::default()).cabe(&m.uso(), m.carregado())
}

// ─── o cache ─────────────────────────────────────────────────────────────────────────────────────

#[derive(Clone, PartialEq)]
struct Chave {
    modelo: String,
    voz: String,
    versao: u32,
    emocao: Emocao,
    /// em centésimos
    intensidade: u32,
    variante: u32,
    semente: u32,
    texto: String,
}

struct Guardada {
    taxa_hz: u32,
    pcm: Vec<u8>,
}

/// As últimas falas completas, só na memória; a menos usada sai primeiro.
#[derive(Default)]
struct Cache {
    itens: VecDeque<(Chave, Arc<Guardada>)>,
    bytes: usize,
}

impl Cache {
    fn achar(&mut self, c: &Chave) -> Option<Arc<Guardada>> {
        let i = self.itens.iter().position(|(k, _)| k == c)?;
        let item = self.itens.remove(i)?;
        let g = item.1.clone();
        self.itens.push_back(item);
        Some(g)
    }

    fn guardar(&mut self, c: Chave, g: Guardada, limite: usize) {
        if let Some(i) = self.itens.iter().position(|(k, _)| *k == c)
            && let Some((_, v)) = self.itens.remove(i)
        {
            self.bytes -= v.pcm.len();
        }
        self.bytes += g.pcm.len();
        self.itens.push_back((c, Arc::new(g)));
        while self.bytes > limite {
            let Some((_, v)) = self.itens.pop_front() else { break };
            self.bytes -= v.pcm.len();
        }
    }
}

// ─── o pedido ────────────────────────────────────────────────────────────────────────────────────

/// Quem fala: um motor daqui ou um provedor (com o modelo, a voz lá e a chave).
enum Alvo {
    Local(Arc<dyn MotorDeVoz>),
    Online { p: &'static ProvedorVoz, modelo: String, voz: String },
}

/// Conta e corta o áudio no caminho para quem pediu.
struct Entrega<'a> {
    para: &'a mut dyn FnMut(ex::PedacoVoz),
    modelo: &'a str,
    do_cache: bool,
    inicio: Instant,
    taxa_hz: u32,
    bytes: usize,
    /// meio valor de 16 bits, à espera da outra metade
    resto: Option<u8>,
    primeiro_ms: Option<f64>,
    /// a fala inteira, para o cache; `None` = passou do limite
    tudo: Option<Vec<u8>>,
}

impl<'a> Entrega<'a> {
    fn nova(para: &'a mut dyn FnMut(ex::PedacoVoz), modelo: &'a str, do_cache: bool, inicio: Instant) -> Self {
        Self { para, modelo, do_cache, inicio, taxa_hz: 0, bytes: 0, resto: None, primeiro_ms: None, tudo: (!do_cache).then(Vec::new) }
    }

    fn pcm(&mut self, taxa_hz: u32, novo: &[u8]) {
        let mut b = Vec::with_capacity(novo.len() + 1);
        b.extend(self.resto.take());
        b.extend_from_slice(novo);
        if b.len() % 2 == 1 {
            self.resto = b.pop();
        }
        for parte in b.chunks(PEDACO) {
            let mut p = ex::PedacoVoz { pcm: parte.to_vec(), ..Default::default() };
            if self.bytes == 0 {
                self.taxa_hz = taxa_hz;
                self.primeiro_ms = Some(self.inicio.elapsed().as_secs_f64() * 1000.0);
                (p.taxa_hz, p.modelo, p.do_cache) = (taxa_hz, self.modelo.into(), self.do_cache);
            }
            self.bytes += parte.len();
            match &mut self.tudo {
                Some(t) if t.len() + parte.len() <= MAX_NO_CACHE => t.extend_from_slice(parte),
                t => *t = None,
            }
            (self.para)(p);
        }
    }

    fn duracao_ms(&self) -> u32 {
        (self.bytes as u64 / 2 * 1000 / u64::from(self.taxa_hz.max(1))) as u32
    }

    fn fim(&mut self) {
        let duracao_ms = self.duracao_ms();
        (self.para)(ex::PedacoVoz { fim: true, duracao_ms, ..Default::default() });
    }
}

pub struct Voz {
    pub vozes: Vozes,
    pub importador: importar::Importador,
    /// os motores locais que o núcleo encaixa
    locais: RwLock<Vec<Arc<local::VoxCpm>>>,
    online: Arc<Online>,
    registro: Arc<Registro>,
    desempenho: Arc<Desempenho>,
    motores: RwLock<Vec<Arc<dyn MotorDeVoz>>>,
    cache: Mutex<Cache>,
    limite_cache: usize,
    escolhas: nivel::Escolhas,
}

fn invalido(m: impl Into<String>) -> Falha {
    Falha::nova(ex::CodigoErro::PedidoInvalido, m)
}

fn indisponivel(m: impl Into<String>) -> Falha {
    Falha::nova(ex::CodigoErro::ModeloIndisponivel, m).com_motivo("voz_indisponivel")
}

fn cancelada() -> Falha {
    Falha::nova(ex::CodigoErro::Cancelado, "fala cancelada").com_motivo("cancelado")
}

/// O nome de um modelo de voz: vazio, um nível, `provedor:modelo` ou o de um motor local (que pode ainda não estar aqui).
pub fn conferir_nome(modelo: &str) -> Result<(), String> {
    if nivel::por_nivel(modelo) {
        return nivel::ler(modelo).map(|_| ());
    }
    if modelo.contains(':') {
        return provedores::separar(modelo).map(|_| ()).ok_or_else(|| {
            let ids: Vec<&str> = provedores::PROVEDORES.iter().map(|p| p.id).collect();
            format!("modelo de voz desconhecido: \"{modelo}\" (use provedor:modelo, com {})", ids.join(", "))
        });
    }
    if modelo.len() > 100 || modelo.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(format!("nome de modelo de voz inválido: \"{modelo}\""));
    }
    Ok(())
}

/// Um WAV de 16 bits, mono.
pub fn wav(taxa_hz: u32, pcm: &[u8]) -> Vec<u8> {
    let n = pcm.len() as u32;
    let mut b = Vec::with_capacity(44 + pcm.len());
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + n).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&taxa_hz.to_le_bytes());
    b.extend_from_slice(&(taxa_hz * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&n.to_le_bytes());
    b.extend_from_slice(pcm);
    b
}

/// A mensagem repete um trecho do que a pessoa escreveu (3 palavras seguidas, ou o texto todo quando é curto)?
pub(crate) fn repete(mensagem: &str, texto: &str) -> bool {
    let palavras = |s: &str| -> Vec<String> { s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|p| !p.is_empty()).map(String::from).collect() };
    let (m, t) = (palavras(mensagem), palavras(texto));
    let n = t.len().min(3);
    n > 0 && t.windows(n).any(|j| m.windows(n).any(|k| k == j))
}

/// A mensagem do provedor sem a fala: se ele repetiu um trecho do texto (3 palavras seguidas, ou o texto todo quando é
/// curto), a parte dele sai inteira e fica só a nossa frase.
fn sem_a_fala(mensagem: &str, texto: &str) -> String {
    if !repete(mensagem, texto) {
        return mensagem.to_string();
    }
    match mensagem.split_once(" — ") {
        Some((nossa, _)) if !repete(nossa, texto) => nossa.to_string(),
        _ => "o provedor recusou a fala".into(),
    }
}

impl Voz {
    pub fn abrir(dados: &Path, online: Arc<Online>, registro: Arc<Registro>, desempenho: Arc<Desempenho>) -> Arc<Self> {
        Self::abrir_com_cache(dados, online, registro, desempenho, MAX_CACHE)
    }

    fn abrir_com_cache(dados: &Path, online: Arc<Online>, registro: Arc<Registro>, desempenho: Arc<Desempenho>, limite_cache: usize) -> Arc<Self> {
        Arc::new(Self { vozes: Vozes::abrir(dados),
            importador: importar::Importador::abrir(dados), locais: RwLock::new(local::VoxCpm::abrir(dados, &registro)), online, registro, desempenho, motores: RwLock::default(), cache: Mutex::default(), limite_cache, escolhas: nivel::Escolhas::default() })
    }

    pub fn local(&self, nome: &str) -> Result<Arc<local::VoxCpm>, String> {
        self.locais().into_iter().find(|m| m.nome() == nome).ok_or_else(|| format!("modelo de voz desconhecido: {nome}"))
    }

    /// Os do catálogo e os que a pessoa adicionou.
    pub fn locais(&self) -> Vec<Arc<local::VoxCpm>> {
        self.locais.read().unwrap().clone()
    }

    /// Deixa a lista igual ao cadastro: quem saiu fecha, quem entrou é encaixado. Os que continuam não param.
    pub fn trocar_adicionados(&self, l: &[crate::cadastro::Adicionado], dados: &Path) {
        let mut saiu = Vec::new();
        {
            let mut locais = self.locais.write().unwrap();
            locais.retain(|m| {
                let fica = [local::Q4.nome, local::Q8.nome].contains(&m.nome()) || l.iter().any(|a| a.id == m.nome());
                if !fica {
                    saiu.push(m.clone());
                }
                fica
            });
            for a in l {
                if !locais.iter().any(|m| m.nome() == a.id)
                    && let Some(m) = local::VoxCpm::adicionado(a, dados, &self.registro)
                {
                    self.encaixar(m.clone());
                    locais.push(m);
                }
            }
            local::VoxCpm::apresentar(&locais);
        }
        self.motores.write().unwrap().retain(|m| !saiu.iter().any(|s| s.nome() == m.nome()));
        saiu.iter().for_each(|m| m.soltar());
    }

    /// O motor encerrou: os motores locais soltam a memória.
    pub fn fechar(&self) {
        self.motores.read().unwrap().iter().for_each(|m| m.fechar());
    }

    /// Liga um motor local.
    pub fn encaixar(&self, m: Arc<dyn MotorDeVoz>) {
        self.motores.write().unwrap().push(m);
    }

    // ─── quem pode falar ─────────────────────────────────────────────────────────────────────────

    fn motor(&self, nome: &str) -> Option<Arc<dyn MotorDeVoz>> {
        self.motores.read().unwrap().iter().find(|m| m.nome() == nome).cloned()
    }

    fn online_pronto(&self, p: &ProvedorVoz) -> Result<String, Falha> {
        self.online.exigir_consentimento()?;
        self.online.chave(p.chave).ok_or_else(|| indisponivel(format!("{}: sem chave configurada (tela Modelos › Online)", p.nome)))
    }

    /// O modelo está pronto e a voz existe nele?
    fn alvo(&self, modelo: &str, voz: &VozSalva) -> Result<Alvo, Falha> {
        if let Some((p, m)) = provedores::separar(modelo) {
            self.online_pronto(p)?;
            let v = voz.online.get(p.id).ok_or_else(|| indisponivel(format!("a voz \"{}\" não tem uma correspondente na {}", voz.nome, p.nome)))?;
            return Ok(Alvo::Online { p, modelo: m.into(), voz: v.clone() });
        }
        if nivel::por_nivel(modelo) {
            return Err(indisponivel(nivel::sem_modelo(modelo)));
        }
        let m = self.motor(modelo).ok_or_else(|| indisponivel(format!("o modelo de voz \"{modelo}\" não existe neste motor")))?;
        m.pronto().map_err(|e| indisponivel(format!("{modelo}: {e}")))?;
        if voz.referencias.is_empty() && voz.modelo != modelo {
            return Err(indisponivel(format!("a voz \"{}\" não tem áudio de referência para o {modelo}", voz.nome)));
        }
        Ok(Alvo::Local(m))
    }

    /// Os modelos a tentar, em ordem. Quem escolhe o modelo fala com ele ou não fala: a reserva é do padrão. Sem padrão,
    /// vale o modelo para o qual a voz foi criada. Um nível vira o motor daqui que o atende (com esta voz); se nenhum
    /// atende, o nível fica na lista e o [`Self::alvo`] diz por quê.
    fn candidatos(&self, pedido: &str, padrao: &Padrao, voz: &VozSalva) -> Vec<String> {
        let lista = if pedido.is_empty() { vec![padrao.modelo.as_str(), padrao.reserva.as_str()] } else { vec![pedido] };
        let mut lista: Vec<String> = lista.into_iter().filter(|m| !m.is_empty()).map(String::from).collect();
        if lista.is_empty() && !voz.modelo.is_empty() {
            lista.push(voz.modelo.clone());
        }
        // ninguém escolheu, mas a voz tem gravações: fala com o que houver nesta máquina
        if lista.is_empty() && !voz.referencias.is_empty() {
            lista.push("@automatico".into());
        }
        let do_nivel = || -> Vec<Candidato> {
            let motores = self.motores.read().unwrap().clone();
            let um = |(m, preferencia): (&Arc<dyn MotorDeVoz>, u32)| Candidato {
                nome: m.nome().into(),
                uso: m.uso(),
                cabe: cabe(m.as_ref()),
                pronto: self.alvo(m.nome(), voz).is_ok(),
                carregado: m.carregado(),
                preferencia,
            };
            // no mesmo nível, o encaixado primeiro
            motores.iter().zip((0..motores.len() as u32).rev()).map(um).collect()
        };
        let mut lista: Vec<String> = lista.into_iter().map(|n| self.escolhas.resolver(&n, do_nivel).unwrap_or(n)).collect();
        lista.dedup();
        lista
    }

    /// O motor local de um nível, com a memória dele e se já foi baixado, para a soma dos conjuntos.
    pub fn do_nivel(&self, n: Nivel) -> Option<(String, Uso, bool)> {
        let motores = self.motores.read().unwrap();
        motores.iter().find(|m| m.uso().nivel() == Some(n)).map(|m| (m.nome().to_string(), m.uso(), m.instalado()))
    }

    /// O que os motores locais têm na memória agora.
    pub fn carregado(&self) -> Uso {
        self.motores.read().unwrap().iter().filter(|m| m.carregado()).fold(Uso::default(), |s, m| s + m.uso())
    }

    /// O que o motor local em uso ainda vai ocupar; `None` = é online, não há, ou já está na memória.
    pub fn por_carregar(&self, padrao: &Padrao) -> Option<Uso> {
        self.motor(&self.em_uso(padrao).ok()?).filter(|m| !m.carregado()).map(|m| m.uso())
    }

    /// O modelo que falaria agora com a voz padrão, ou por que nenhum.
    pub fn em_uso(&self, padrao: &Padrao) -> Result<String, Falha> {
        let voz = self.vozes.achar("").ok_or_else(|| indisponivel("crie uma voz na tela Voz do motor"))?;
        let mut primeira = None;
        for nome in self.candidatos("", padrao, &voz) {
            match self.alvo(&nome, &voz) {
                Ok(_) => return Ok(nome),
                Err(f) => primeira = primeira.or(Some(f)),
            }
        }
        Err(primeira.unwrap_or_else(|| indisponivel("escolha o modelo de voz padrão em Configurações, no motor")))
    }

    /// Todos os modelos: (nome, descrição, online, emoções, por que não está pronto).
    pub fn modelos(&self) -> Vec<(ex::ModeloVoz, String)> {
        let locais: Vec<_> = self.motores.read().unwrap().clone();
        let mut l: Vec<(ex::ModeloVoz, String)> = locais
            .iter()
            .map(|m| {
                let motivo = m.pronto().err().unwrap_or_default();
                (ex::ModeloVoz { nome: m.nome().into(), online: false, pronto: motivo.is_empty(), motivo, emocoes: m.emocoes(), uso: Some(m.uso().no_contrato(cabe(m.as_ref()))) }, m.descricao().to_string())
            })
            .collect();
        for p in provedores::PROVEDORES {
            let motivo = self.online_pronto(p).err().map(|f| f.mensagem).unwrap_or_default();
            l.extend(p.modelos.iter().map(|m| {
                (ex::ModeloVoz { nome: format!("{}:{}", p.id, m.id), online: true, pronto: motivo.is_empty(), motivo: motivo.clone(), emocoes: m.emocoes, uso: None }, m.descricao.to_string())
            }));
        }
        l
    }

    pub fn estado(&self, padrao: &Padrao) -> ex::EstadoVoz {
        let da_vez = self.vozes.padrao();
        let falta = self.em_uso(padrao).err();
        ex::EstadoVoz {
            modelos: self.modelos().into_iter().map(|(m, _)| m).collect(),
            vozes: self
                .vozes
                .listar()
                .iter()
                .map(|v| (v, v.procedencia()))
                .map(|(v, p)| ex::VozSalva {
                    id: v.id.clone(),
                    nome: v.nome.clone(),
                    idioma: v.idioma.clone(),
                    modelo: v.modelo.clone(),
                    emocoes: vozes::emocoes_com_referencia(v),
                    padrao: v.id == da_vez,
                    genero: v.genero.map_or("", vozes::Genero::nome).into(),
                    faixa: v.faixa.map_or("", vozes::Faixa::nome).into(),
                    origem: p.origem,
                    licenca: p.licenca,
                    autorizada: p.autorizada,
                    sintetica: p.sintetica,
                })
                .collect(),
            disponivel: falta.is_none(),
            motivo: falta.map(|f| f.mensagem).unwrap_or_default(),
        }
    }

    /// As vozes que o provedor oferece para a chave. Não gera fala (não custa), mas já fala com o provedor: pede o aceite.
    pub fn listar_do_provedor(&self, provedor: &str, idioma: &str) -> Result<Vec<VozListada>, Falha> {
        let p = provedores::provedor(provedor).ok_or_else(|| invalido(format!("provedor de voz desconhecido: {provedor}")))?;
        let idioma = if idioma.is_empty() { "pt-BR" } else { idioma };
        if !provedores::id_de_voz_valido(idioma) {
            return Err(invalido("idioma inválido"));
        }
        let chave = self.online_pronto(p)?;
        let url = provedores::url_das_vozes(p, &self.online.url_de(p.id, p.url_padrao), idioma);
        let v = http::obter_json(&url, &provedores::cabecalhos(p, &chave), &chave).map_err(|e| e.falha(p.nome))?;
        Ok(provedores::ler_vozes(p, &v, idioma))
    }

    // ─── falar ───────────────────────────────────────────────────────────────────────────────────

    /// Fala (bloqueia: chame fora das threads do gRPC). Os pedaços saem por `para` assim que ficam prontos; `cancelado`
    /// para no meio.
    pub fn falar(&self, q: &ex::PedidoFalar, padrao: &Padrao, origem: &str, cancelado: &dyn Fn() -> bool, para: &mut dyn FnMut(ex::PedacoVoz)) -> Result<(), Falha> {
        self.falar_tomada(q, None, padrao, origem, cancelado, para)
    }

    /// Com outra semente que não a guardada para a emoção: é como a tela experimenta tomadas.
    pub fn falar_tomada(
        &self,
        q: &ex::PedidoFalar,
        semente: Option<u32>,
        padrao: &Padrao,
        origem: &str,
        cancelado: &dyn Fn() -> bool,
        para: &mut dyn FnMut(ex::PedacoVoz),
    ) -> Result<(), Falha> {
        let texto = q.texto.trim();
        if texto.is_empty() {
            return Err(invalido("diga o texto da fala"));
        }
        let n = texto.chars().count();
        if n > MAX_CARACTERES {
            return Err(invalido(format!("a fala pode ter até {MAX_CARACTERES} caracteres (tem {n})")));
        }
        let emocao = Emocao::ler(&q.emocao).map_err(invalido)?;
        if !(0.0..=1.0).contains(&q.intensidade) {
            return Err(invalido("a intensidade vai de 0 a 1"));
        }
        let intensidade = if q.intensidade == 0.0 { INTENSIDADE_PADRAO } else { q.intensidade };
        let voz = self.vozes.achar(&q.voz).ok_or_else(|| {
            indisponivel(if q.voz.is_empty() { "crie uma voz na tela Voz do motor".into() } else { format!("a voz \"{}\" não existe", q.voz) })
        })?;
        let mut primeira: Option<Falha> = None;
        for (i, nome) in self.candidatos(&q.modelo, padrao, &voz).iter().enumerate() {
            if cancelado() {
                return Err(cancelada());
            }
            let alvo = match self.alvo(nome, &voz) {
                Ok(a) => a,
                Err(f) => {
                    primeira = primeira.or(Some(f));
                    continue;
                }
            };
            let mut comecou = false;
            let mut para = |p: ex::PedacoVoz| {
                comecou = true;
                para(p)
            };
            match self.falar_com(&alvo, nome, i > 0, &voz, texto, (emocao, intensidade), semente.unwrap_or_else(|| voz.semente(nome, emocao)), origem, cancelado, &mut para) {
                Ok(()) => return Ok(()),
                // trocar de voz no meio da frase é pior do que parar
                Err(f) if comecou || f.codigo == ex::CodigoErro::Cancelado => return Err(f),
                Err(f) => primeira = primeira.or(Some(f)),
            }
        }
        let f = primeira.unwrap_or_else(|| indisponivel("escolha o modelo de voz padrão em Configurações, no motor"));
        if f.codigo == ex::CodigoErro::ConsentimentoOnline {
            // a recusa aparece na Depuração, como nos modelos de conversa e 3D
            let modelo = if q.modelo.is_empty() { padrao.modelo.clone() } else { q.modelo.clone() };
            self.medir(&modelo, origem, Instant::now(), &Err(f.clone()), None);
        }
        Err(f)
    }

    #[allow(clippy::too_many_arguments)]
    fn falar_com(
        &self,
        alvo: &Alvo,
        nome: &str,
        reserva: bool,
        voz: &VozSalva,
        texto: &str,
        (emocao, intensidade): (Emocao, f32),
        semente: u32,
        origem: &str,
        cancelado: &dyn Fn() -> bool,
        para: &mut dyn FnMut(ex::PedacoVoz),
    ) -> Result<(), Falha> {
        let interpreta = match alvo {
            Alvo::Local(m) => m.emocoes(),
            Alvo::Online { p, modelo, .. } => p.emocoes(modelo),
        };
        // onde a emoção não muda nada, ela não separa uma fala da outra no cache
        let emocao = if interpreta { emocao } else { Emocao::Neutra };
        let intensidade = if emocao == Emocao::Neutra { INTENSIDADE_PADRAO } else { intensidade };
        let variante = || if let Alvo::Local(m) = alvo { m.variante() } else { 0 };
        let mut chave =
            Chave { variante: variante(), semente, modelo: nome.into(), voz: voz.id.clone(), versao: voz.versao, emocao, intensidade: (intensidade * 100.0).round() as u32, texto: texto.into() };
        let t0 = Instant::now();
        let guardada = self.cache.lock().unwrap().achar(&chave);
        if let Some(g) = guardada {
            let mut e = Entrega::nova(para, nome, true, t0);
            e.pcm(g.taxa_hz, &g.pcm);
            e.fim();
            self.anotar(nome, texto, reserva, &e, &Ok(()));
            return Ok(());
        }
        let mut e = Entrega::nova(para, nome, false, t0);
        let r = match alvo {
            Alvo::Local(m) => {
                let r = self.falar_local(m.as_ref(), voz, texto, emocao, intensidade, semente, cancelado, &mut e);
                self.medir(nome, origem, t0, &r, None);
                r
            }
            Alvo::Online { p, modelo, voz: v } => {
                let f = FalaOnline { texto, voz: v, idioma: &voz.idioma, emocao, intensidade, semente };
                self.falar_online(p, modelo, &f, origem, cancelado, &mut e)
            }
        };
        if r.is_ok() {
            e.fim();
            if let Some(pcm) = e.tudo.take() {
                // o motor pode ter decidido a qualidade só agora, ao abrir
                chave.variante = variante();
                self.cache.lock().unwrap().guardar(chave, Guardada { taxa_hz: e.taxa_hz, pcm }, self.limite_cache);
            }
        }
        self.anotar(nome, texto, reserva, &e, &r);
        r
    }

    /// Só números no registro: nem o texto nem o nome da voz.
    fn anotar(&self, modelo: &str, texto: &str, reserva: bool, e: &Entrega, r: &Result<(), Falha>) {
        self.registro.publicar(json!({
            "tipo": "voz", "acao": "fala", "modelo": modelo, "reserva": reserva, "do_cache": e.do_cache, "caracteres": texto.chars().count(),
            "duracao_ms": e.duracao_ms(), "primeiro_ms": e.primeiro_ms, "ms": e.inicio.elapsed().as_secs_f64() * 1000.0,
            "motivo": r.as_ref().err().map(motivo_de).unwrap_or_default(),
        }));
    }

    /// Deixa um motor daqui na memória, com a voz padrão, antes da primeira fala (bloqueia).
    pub fn carregar(&self, modelo: &str) -> Result<(), Falha> {
        let voz = self.vozes.achar("").ok_or_else(|| indisponivel("para carregar a voz, crie antes uma na tela Voz: o modelo abre com a gravação dela"))?;
        let Alvo::Local(m) = self.alvo(modelo, &voz)? else { return Err(invalido("um modelo online não fica na memória deste computador")) };
        let emocao = Emocao::Neutra;
        m.carregar(&self.montar(&voz, "", emocao, INTENSIDADE_PADRAO, voz.semente(modelo, emocao)), &|| false)
    }

    /// O pedido para um motor daqui, com as gravações da voz.
    fn montar<'a>(&self, voz: &'a VozSalva, texto: &'a str, emocao: Emocao, intensidade: f32, semente: u32) -> Fala<'a> {
        // a da emoção, senão a neutra, senão a que houver
        let qual = [emocao, Emocao::Neutra].into_iter().chain(EMOCOES).find(|x| voz.referencias.contains_key(x));
        let referencias = qual.map(|x| voz.referencias[&x].iter().map(|r| (self.vozes.arquivo(voz, x, r), r.transcricao.as_str())).collect()).unwrap_or_default();
        let outras = voz.referencias.iter().filter(|(x, _)| Some(**x) != qual).map(|(x, l)| l.iter().map(|r| (self.vozes.arquivo(voz, *x, r), r.transcricao.as_str())).collect()).collect();
        Fala { texto, idioma: &voz.idioma, emocao, intensidade, semente, referencias, outras, referencia_da_emocao: qual == Some(emocao) }
    }

    #[allow(clippy::too_many_arguments)]
    fn falar_local(&self, m: &dyn MotorDeVoz, voz: &VozSalva, texto: &str, emocao: Emocao, intensidade: f32, semente: u32, cancelado: &dyn Fn() -> bool, e: &mut Entrega) -> Result<(), Falha> {
        let f = self.montar(voz, texto, emocao, intensidade, semente);
        m.falar(&f, cancelado, &mut |p| e.pcm(p.taxa_hz, &p.pcm))?;
        if cancelado() {
            return Err(cancelada());
        }
        if e.bytes == 0 { Err(Falha::interna(format!("o {} não devolveu áudio", m.nome()))) } else { Ok(()) }
    }

    fn falar_online(&self, p: &'static ProvedorVoz, modelo: &str, f: &FalaOnline, origem: &str, cancelado: &dyn Fn() -> bool, e: &mut Entrega) -> Result<(), Falha> {
        // o aceite e a chave conferidos de novo, na hora de enviar
        let chave = self.online_pronto(p)?;
        let pedido = provedores::pedido(p, &self.online.url_de(p.id, p.url_padrao), modelo, &chave, f);
        let t0 = e.inicio;
        let mut c = Chamada {
            id: chamadas::novo_id(),
            origem: origem.into(),
            tipo: "voz".into(),
            provedor: p.id.into(),
            inicio_unix_ms: agora_ms() as u64,
            metodo: "POST".into(),
            url: segredos::url(&pedido.req.url),
            cabecalhos_pedido: segredos::cabecalhos(&pedido.req.cabecalhos),
            medidas: Medidas { modelo_pedido: format!("{}:{modelo}", p.id), chamadas: 1, ..Default::default() },
            ..Default::default()
        };
        c.pedido_id = format!("voz-{}", c.id);
        c.linha_do_tempo.push(Marco { nome: "começo".into(), ms: 0.0 });
        let fora = || cancelado() || !self.online.aceito();
        let mut tokens = None;
        let r = self.receber(&pedido, &chave, f.texto, t0, &fora, e, &mut c, &mut tokens);
        let r = r.map_err(|x| match x.motivo {
            // revogou no meio: a recusa é a do aceite, não um cancelamento de quem pediu
            "cancelado" => self.online.exigir_consentimento().err().unwrap_or_else(cancelada),
            _ => {
                let mut x = x;
                x.mensagem = sem_a_fala(&x.mensagem, f.texto);
                if x.status == 404 {
                    x.mensagem = format!("o modelo ou a voz não existe nesta conta (404): confira \"{modelo}\" e \"{}\"", f.voz);
                }
                x.falha(p.nome)
            }
        });
        let total = t0.elapsed().as_secs_f64() * 1000.0;
        if let Some(ms) = e.primeiro_ms {
            c.linha_do_tempo.push(Marco { nome: "primeiro áudio".into(), ms });
        }
        c.linha_do_tempo.push(Marco { nome: "fim".into(), ms: total });
        let ultima = c.tentativas.last().cloned().unwrap_or_default();
        let m = &mut c.medidas;
        (m.ttft_ms, m.total_ms, m.status_http) = (e.primeiro_ms, total, ultima.status);
        m.limites = chamadas::limites(&ultima.cabecalhos);
        m.id_no_provedor = m.id_no_provedor.take().or_else(|| chamadas::id_no_provedor(&ultima.cabecalhos));
        m.repeticoes = c.tentativas.iter().filter(|t| t.espera_ms.is_some()).count() as u32;
        (m.tokens_entrada, m.tokens_saida) = (tokens.map(|t| t.0), tokens.map(|t| t.1));
        if ultima.status.is_some_and(|s| (200..300).contains(&s)) {
            m.custo_usd = provedores::custo(p, modelo, f.texto.chars().count(), tokens, c.inicio_unix_ms);
            m.custo_origem = if m.custo_usd.is_some() { "estimado".into() } else { String::new() };
        }
        self.medir(&c.medidas.modelo_pedido.clone(), origem, t0, &r, Some(c));
        r
    }

    #[allow(clippy::too_many_arguments)]
    fn receber(
        &self,
        pedido: &provedores::PedidoOnline,
        chave: &str,
        texto: &str,
        t0: Instant,
        fora: &dyn Fn() -> bool,
        e: &mut Entrega,
        c: &mut Chamada,
        tokens: &mut Option<(u32, u32)>,
    ) -> Result<(), ErroOnline> {
        // quem ouve está esperando: uma repetição curta e, se não der, a reserva
        let modo = Modo {
            tipo: pedido.tipo,
            binario: pedido.leitura == Leitura::Pcm,
            tentativas: 1,
            so_recusa: true,
            espera_max: Duration::from_secs(2),
            ocioso: Duration::from_secs(20),
        };
        let mut fluxo = http::abrir_com(&pedido.req, modo, chave, t0, fora, &mut |mut t| {
            // o corpo do erro pode repetir a fala: não fica nem na depuração
            t.corpo_erro.clear();
            t.mensagem = sem_a_fala(&t.mensagem, texto);
            c.tentativas.push(t);
        })?;
        let (mut sse, mut acabou) = (Sse::default(), pedido.leitura == Leitura::Pcm);
        loop {
            let linha = match fluxo.proxima(fora)? {
                Proxima::Bytes(b, _) => {
                    e.pcm(provedores::TAXA_HZ, &b);
                    continue;
                }
                Proxima::Linha(l, _) => Some(l),
                Proxima::Fim if pedido.leitura == Leitura::Pcm => break,
                Proxima::Fim => None,
            };
            let ev = provedores::ler_linha(&mut sse, linha.as_deref())?;
            if !ev.pcm.is_empty() {
                e.pcm(provedores::TAXA_HZ, &ev.pcm);
            }
            *tokens = ev.tokens.or(*tokens);
            if ev.id.is_some() {
                c.medidas.id_no_provedor = ev.id;
            }
            acabou |= ev.fim;
            if ev.fim || linha.is_none() {
                break;
            }
        }
        match e.bytes {
            0 => Err(ErroOnline::novo(0, "provedor", "não devolveu áudio")),
            _ if !acabou => Err(ErroOnline::novo(0, "rede", "a fala chegou cortada")),
            _ => Ok(()),
        }
    }

    /// Uma medida por tentativa de fala; a online leva a chamada para a Depuração (nunca com o conteúdo).
    fn medir(&self, modelo: &str, origem: &str, t0: Instant, r: &Result<(), Falha>, chamada: Option<Chamada>) {
        let motivo = r.as_ref().err().map(motivo_de).unwrap_or_default();
        let erro = r.as_ref().err().map(|f| f.mensagem.clone()).unwrap_or_default();
        let resultado: String = chamadas::resultado_do_motivo(&motivo).into();
        let duracao_ms = t0.elapsed().as_secs_f64() * 1000.0;
        let provedor = provedores::separar(modelo).map(|(p, _)| p.id.to_string()).unwrap_or_default();
        let (pedido_id, inicio_unix_ms) = match &chamada {
            Some(c) => (c.pedido_id.clone(), c.inicio_unix_ms),
            None => (format!("voz-{}", chamadas::novo_id()), (agora_ms() as u64).saturating_sub(duracao_ms as u64)),
        };
        let online = chamada.map(|mut c| {
            (c.resultado, c.motivo, c.erro) = (resultado.clone(), motivo.clone(), erro.clone());
            self.online.chamadas.guardar(c, None).medidas
        });
        self.desempenho.guardar(Medida {
            inicio_unix_ms,
            pedido_id,
            origem: origem.into(),
            modelo: modelo.into(),
            dispositivo: if provedor.is_empty() { "local".into() } else { "online".into() },
            provedor,
            resultado,
            motivo,
            erro,
            fim: if r.is_ok() { "fim".into() } else { String::new() },
            duracao_ms,
            online,
            ..Default::default()
        });
    }
}

fn motivo_de(f: &Falha) -> String {
    match f {
        f if f.codigo == ex::CodigoErro::Cancelado => "cancelado".into(),
        f if f.motivo.is_empty() => "erro".into(),
        f => f.motivo.clone(),
    }
}
