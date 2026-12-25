//! Música e efeitos sonoros gerados neste computador (audio.cpp, num processo por tarefa), uma tarefa por vez, com a fila, o
//! andamento e o cancelamento das imagens.
//!
//! ```text
//! tela ou gRPC ─► Som::criar ─► fila (prioridade) ─► audiocpp_server ─► dados\som\tarefas\<id>\som-1.wav
//! ```
//!
//! O modelo entra na memória no começo da tarefa e sai com o processo. Nada sai do computador.

mod gerar;
pub mod modelos;
pub mod onda;
#[cfg(test)]
mod testes;

use crate::config::Padrao;
use crate::desempenho::{Desempenho, Medida};
use crate::fila::Fila;
use crate::online::chamadas;
use crate::registro::{Registro, agora_ms};
use crate::saida::Falha;
use modelos::ModeloSom;
use protocolo::externo as ex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::broadcast;

const MAX_PROMPT: usize = 2_000;
const MAX_LETRA: usize = 8_000;
pub const MAX_QUANTIDADE: u32 = 8;
const BPM: std::ops::RangeInclusive<u32> = 30..=300;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tipo {
    #[default]
    Musica,
    Efeito,
}

impl Tipo {
    pub fn nome(self) -> &'static str {
        match self {
            Tipo::Musica => "musica",
            Tipo::Efeito => "efeito",
        }
    }

    pub fn ler(nome: &str) -> Option<Self> {
        [Tipo::Musica, Tipo::Efeito].into_iter().find(|t| t.nome() == nome)
    }
}

/// Zero ou vazio = o padrão do modelo.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct PedidoSom {
    pub modelo: String,
    pub tipo: Tipo,
    pub prompt: String,
    /// só música; vazio = instrumental
    pub letra: String,
    pub segundos: f32,
    /// só música; 0 = livre
    pub bpm: u32,
    /// só música, ex.: "Am", "F#"; vazio = livre
    pub tom: String,
    /// emenda o fim no começo
    pub repetir: bool,
    /// ausente = sorteada (e gravada aqui). O som N usa semente + N − 1
    pub semente: Option<u32>,
    pub quantidade: u32,
    /// maior sai antes na fila
    pub prioridade: i32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Estado {
    #[default]
    NaFila,
    Gerando,
    Pronta,
    Erro,
    Cancelada,
    /// o motor fechou no meio
    Interrompida,
}

impl Estado {
    pub fn terminou(self) -> bool {
        !matches!(self, Estado::NaFila | Estado::Gerando)
    }
    pub fn nome(self) -> &'static str {
        match self {
            Estado::NaFila => "na_fila",
            Estado::Gerando => "gerando",
            Estado::Pronta => "pronta",
            Estado::Erro => "erro",
            Estado::Cancelada => "cancelada",
            Estado::Interrompida => "interrompida",
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct TarefaSom {
    pub id: String,
    pub pedido: PedidoSom,
    /// painel | grpc
    pub origem: String,
    pub estado: Estado,
    /// 0 a 1
    pub progresso: f32,
    pub etapa: String,
    pub erro: String,
    pub motivo: String,
    pub criada_ms: u64,
    /// quando saiu da fila
    pub inicio_ms: u64,
    pub fim_ms: u64,
    pub placa: String,
    /// na pasta da tarefa: som-N.wav
    pub arquivos: Vec<String>,
    pub taxa_hz: u32,
    pub canais: u32,
}

pub struct Som {
    pasta: PathBuf,
    registro: Arc<Registro>,
    desempenho: Arc<Desempenho>,
    tarefas: Mutex<BTreeMap<String, TarefaSom>>,
    cancelar: Mutex<HashMap<String, Arc<AtomicBool>>>,
    fila: Fila,
    mudancas: broadcast::Sender<TarefaSom>,
    ocupado: AtomicBool,
    /// os downloads, pelo arquivo dos pesos
    baixando: Mutex<HashMap<&'static str, modelos::Baixando>>,
    escolhas: crate::nivel::Escolhas,
}

fn invalido(m: impl Into<String>) -> Falha {
    Falha::nova(ex::CodigoErro::PedidoInvalido, m)
}

/// O id vira nome de pasta: só o que `criar` gera.
fn id_valido(id: &str) -> bool {
    !id.is_empty() && id.len() < 80 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// "Am", "F#", "Bb minor" → o nome por extenso que o modelo conhece ("A minor").
fn ler_tom(tom: &str) -> Result<String, String> {
    let ruim = || format!("tom desconhecido: \"{tom}\" (ex.: C, F#, Bb, Am, C#m)");
    let t = tom.trim();
    let mut letras = t.chars();
    let nota = letras.next().filter(|c| ('A'..='G').contains(c)).ok_or_else(ruim)?;
    let resto = letras.as_str();
    let (acidente, resto) = match resto.chars().next() {
        Some(c @ ('#' | 'b')) => (c.to_string(), &resto[1..]),
        _ => (String::new(), resto),
    };
    let modo = match resto.trim() {
        "" | "maj" | "major" => "major",
        "m" | "min" | "minor" => "minor",
        _ => return Err(ruim()),
    };
    Ok(format!("{nota}{acidente} {modo}"))
}

impl Som {
    pub fn abrir(dados: &Path, registro: Arc<Registro>, desempenho: Arc<Desempenho>) -> Arc<Self> {
        let pasta = dados.join("som");
        let mut tarefas = BTreeMap::new();
        for e in std::fs::read_dir(pasta.join("tarefas")).into_iter().flatten().flatten() {
            let Some(mut t) = std::fs::read(e.path().join("tarefa.json")).ok().and_then(|b| serde_json::from_slice::<TarefaSom>(&b).ok())
            else {
                continue;
            };
            if !id_valido(&t.id) || e.file_name().to_string_lossy() != t.id {
                continue;
            }
            // um teste que o fechamento interrompeu
            if t.origem == crate::testar::ORIGEM {
                let _ = std::fs::remove_dir_all(e.path());
                continue;
            }
            if !t.estado.terminou() {
                t.estado = Estado::Interrompida;
                t.erro = "o motor fechou antes de o som ficar pronto".into();
            }
            tarefas.insert(t.id.clone(), t);
        }
        Arc::new(Self {
            pasta,
            registro,
            desempenho,
            tarefas: Mutex::new(tarefas),
            cancelar: Mutex::default(),
            fila: Fila::default(),
            mudancas: broadcast::channel(1024).0,
            ocupado: AtomicBool::new(false),
            baixando: Mutex::default(),
            escolhas: crate::nivel::Escolhas::default(),
        })
    }

    pub fn assinar(&self) -> broadcast::Receiver<TarefaSom> {
        self.mudancas.subscribe()
    }

    /// Da mais nova para a mais antiga.
    pub fn tarefas(&self) -> Vec<TarefaSom> {
        let mut v: Vec<_> = self.tarefas.lock().unwrap().values().filter(|t| t.origem != crate::testar::ORIGEM).cloned().collect();
        v.sort_by(|a, b| b.criada_ms.cmp(&a.criada_ms).then(b.id.cmp(&a.id)));
        v
    }

    pub fn tarefa(&self, id: &str) -> Option<TarefaSom> {
        self.tarefas.lock().unwrap().get(id).cloned()
    }

    pub fn pasta_da_tarefa(&self, id: &str) -> PathBuf {
        self.pasta.join("tarefas").join(id)
    }

    /// Um som da tarefa (só os que ela declara).
    pub fn arquivo(&self, id: &str, nome: &str) -> Option<PathBuf> {
        let t = self.tarefa(id)?;
        t.arquivos.iter().any(|a| a == nome).then(|| self.pasta_da_tarefa(id).join(nome)).filter(|p| p.exists())
    }

    /// Um som está sendo gerado agora?
    pub fn gerando(&self) -> bool {
        self.ocupado.load(Ordering::SeqCst)
    }

    /// O modelo que gera agora: o padrão, ou a reserva quando ele não está baixado (ou, por nível, quando nada dele cabe).
    pub fn em_uso(&self, tipo: Tipo, p: &Padrao) -> Option<String> {
        [&p.modelo, &p.reserva]
            .into_iter()
            .filter(|m| !m.is_empty())
            .filter_map(|m| self.escolhas.resolver(m, || self.candidatos(tipo)))
            .find(|m| modelos::achar(m).is_some_and(|m| m.faz(tipo) && self.modelo_baixado(m)))
    }

    fn mudar(&self, id: &str, f: impl FnOnce(&mut TarefaSom)) -> Option<TarefaSom> {
        // grava e avisa ainda com a trava: fora dela, duas mudanças juntas podiam deixar em disco a mais velha
        let mut g = self.tarefas.lock().unwrap();
        let t = g.get_mut(id)?;
        f(t);
        let t = t.clone();
        self.gravar(&t);
        let _ = self.mudancas.send(t.clone());
        Some(t)
    }

    fn gravar(&self, t: &TarefaSom) {
        let pasta = self.pasta_da_tarefa(&t.id);
        let tmp = pasta.join("tarefa.json.tmp");
        if std::fs::write(&tmp, serde_json::to_vec_pretty(t).unwrap_or_default()).is_ok() {
            let _ = std::fs::rename(&tmp, pasta.join("tarefa.json"));
        }
    }

    /// Confere o pedido e troca o que veio vazio pelo padrão do modelo.
    fn completar(&self, mut q: PedidoSom) -> Result<(PedidoSom, &'static ModeloSom), Falha> {
        let m = if q.modelo.is_empty() {
            let serve = || modelos::todos().into_iter().filter(|m| m.faz(q.tipo));
            serve().find(|m| self.modelo_baixado(m)).or_else(|| serve().next()).ok_or_else(|| invalido("nenhum modelo faz isso"))?
        } else {
            modelos::achar(&q.modelo).ok_or_else(|| invalido(format!("modelo de som desconhecido: \"{}\"", q.modelo)))?
        };
        if !m.faz(q.tipo) {
            return Err(invalido(format!("o {} não faz {}", m.nome, if q.tipo == Tipo::Musica { "música" } else { "efeitos" })));
        }
        q.modelo = m.id.into();
        // antes de tudo, como nas imagens: nem a fila vê um pedido assim
        crate::conteudo::conferir(&format!("{}\n{}", q.prompt, q.letra), "", crate::conteudo::Uso::Criar)?;
        (q.prompt, q.letra, q.tom) = (q.prompt.trim().into(), q.letra.trim().into(), q.tom.trim().into());
        if q.prompt.is_empty() {
            return Err(invalido(if q.tipo == Tipo::Musica {
                "descreva a música: estilo, instrumentos, clima"
            } else {
                "descreva o som que você quer"
            }));
        }
        if q.prompt.len() > MAX_PROMPT || q.letra.len() > MAX_LETRA {
            return Err(invalido(format!("a descrição pode ter até {MAX_PROMPT} caracteres, e a letra até {MAX_LETRA}")));
        }
        if q.tipo == Tipo::Efeito && (!q.letra.is_empty() || q.bpm > 0 || !q.tom.is_empty()) {
            return Err(invalido("letra, bpm e tom são só para música"));
        }
        if !m.letra && !q.letra.is_empty() {
            return Err(invalido(format!("o {} não canta letra", m.nome)));
        }
        if q.bpm > 0 && !BPM.contains(&q.bpm) {
            return Err(invalido(format!("bpm: de {} a {}", BPM.start(), BPM.end())));
        }
        if !q.tom.is_empty() {
            ler_tom(&q.tom).map_err(invalido)?;
        }
        if q.segundos == 0.0 {
            q.segundos = m.segundos;
        }
        // com emenda, gera-se um pouco a mais: o total precisa caber no modelo
        let maximo = if q.repetir { m.segundos_max - m.sobra } else { m.segundos_max };
        if !(m.segundos_min..=maximo).contains(&q.segundos) {
            return Err(invalido(
                format!("duração: de {} a {maximo} segundos{}", m.segundos_min, if q.repetir { " num trecho que repete" } else { "" })
                    .replace('.', ","),
            ));
        }
        if q.repetir && q.bpm > 0 {
            // o trecho fecha em compassos inteiros de 4 tempos: sem isso, a emenda tropeça no ritmo
            let compasso = 240.0 / q.bpm as f32;
            let cabem = (maximo / compasso).floor().max(1.0);
            q.segundos = (q.segundos / compasso).round().clamp(1.0, cabem) * compasso;
        }
        q.quantidade = q.quantidade.max(1);
        if q.quantidade > MAX_QUANTIDADE {
            return Err(invalido(format!("até {MAX_QUANTIDADE} sons por vez")));
        }
        Ok((q, m))
    }

    /// Cria a tarefa e volta na hora; o andamento chega por `assinar` (ou por `tarefa`).
    pub fn criar(self: &Arc<Self>, q: PedidoSom, origem: &str) -> Result<TarefaSom, Falha> {
        let (mut q, m) = self.completar(q)?;
        if !self.modelo_baixado(m) && !self.comando_de_teste() {
            return Err(Falha::nova(ex::CodigoErro::ModeloIndisponivel, format!("o {} não está baixado: baixe na tela Modelos, aba Áudio", m.nome))
                .com_motivo("modelo_ausente"));
        }
        let novo = chamadas::novo_id();
        q.semente = Some(q.semente.unwrap_or_else(|| crate::imagens::sortear(&novo)).min(i32::MAX as u32 - MAX_QUANTIDADE));
        let id = format!("som-{novo}");
        let pasta = self.pasta_da_tarefa(&id);
        std::fs::create_dir_all(&pasta).map_err(|e| Falha::interna(format!("não deu para gravar a tarefa em {}: {e}", pasta.display())))?;
        let t = TarefaSom {
            id: id.clone(),
            pedido: q,
            origem: origem.into(),
            etapa: "na fila".into(),
            criada_ms: agora_ms() as u64,
            ..Default::default()
        };
        self.gravar(&t);
        self.tarefas.lock().unwrap().insert(id.clone(), t.clone());
        let _ = self.mudancas.send(t.clone());
        self.comecar(&t);
        Ok(t)
    }

    fn comecar(self: &Arc<Self>, t: &TarefaSom) {
        let bandeira = Arc::new(AtomicBool::new(false));
        self.cancelar.lock().unwrap().insert(t.id.clone(), bandeira.clone());
        self.fila.entrar(&t.id, t.pedido.prioridade);
        let (eu, nome) = (self.clone(), t.id.clone());
        let feito = std::thread::Builder::new().name(format!("som {nome}")).spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| eu.rodar(&nome, &bandeira)));
            eu.terminar(&nome, r.unwrap_or_else(|_| Err(Falha::interna("a geração do som falhou"))));
        });
        if feito.is_err() {
            self.terminar(&t.id, Err(Falha::interna("não deu para começar a tarefa")));
        }
    }

    /// Espera a vez, roda e solta a vaga.
    fn rodar(&self, id: &str, bandeira: &AtomicBool) -> Result<(), Falha> {
        let parar = || bandeira.load(Ordering::Relaxed);
        while !self.fila.e_a_vez(id) || self.ocupado.swap(true, Ordering::SeqCst) {
            if parar() {
                return Err(Falha::nova(ex::CodigoErro::Cancelado, "cancelada antes de começar"));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let t0 = Instant::now();
        let t = self.mudar(id, |t| {
            t.estado = Estado::Gerando;
            t.etapa = "preparando".into();
            t.inicio_ms = agora_ms() as u64;
        });
        // um pânico no meio não pode deixar a vaga presa
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match &t {
            Some(t) => self.gerar(t, &parar),
            None => Err(Falha::interna("a tarefa sumiu")),
        }));
        self.ocupado.store(false, Ordering::SeqCst);
        let r = r.unwrap_or_else(|_| Err(Falha::interna("a geração do som falhou")));
        if let Some(t) = t {
            self.medir(&t, &r, t0);
        }
        r
    }

    fn terminar(&self, id: &str, r: Result<(), Falha>) {
        self.cancelar.lock().unwrap().remove(id);
        self.fila.sair(id);
        let t = self.mudar(id, |t| {
            t.fim_ms = agora_ms() as u64;
            match r {
                Ok(()) => (t.estado, t.progresso, t.etapa) = (Estado::Pronta, 1.0, "pronta".into()),
                Err(f) => {
                    let cancelada = f.codigo == ex::CodigoErro::Cancelado;
                    t.estado = if cancelada { Estado::Cancelada } else { Estado::Erro };
                    t.motivo = if cancelada { "cancelado".into() } else { f.motivo };
                    t.erro = f.mensagem;
                }
            }
        });
        if let Some(t) = t {
            self.registro.publicar(json!({ "tipo": "som", "tarefa": t.id, "estado": t.estado.nome(), "modelo": t.pedido.modelo }));
        }
    }

    fn medir(&self, t: &TarefaSom, r: &Result<(), Falha>, t0: Instant) {
        let motivo = match r {
            Ok(()) => String::new(),
            Err(f) if f.codigo == ex::CodigoErro::Cancelado => "cancelado".into(),
            Err(f) if f.motivo.is_empty() => "erro".into(),
            Err(f) => f.motivo.clone(),
        };
        self.desempenho.guardar(Medida {
            inicio_unix_ms: t.criada_ms,
            pedido_id: t.id.clone(),
            origem: t.origem.clone(),
            modelo: format!("{} (som)", modelos::achar(&t.pedido.modelo).map_or(t.pedido.modelo.as_str(), |m| m.nome)),
            dispositivo: "cuda".into(),
            resultado: chamadas::resultado_do_motivo(&motivo).into(),
            motivo,
            erro: r.as_ref().err().map(|f| f.mensagem.clone()).unwrap_or_default(),
            fim: if r.is_ok() { "fim".into() } else { String::new() },
            duracao_ms: t0.elapsed().as_secs_f64() * 1000.0,
            ..Default::default()
        });
    }

    pub fn cancelar(&self, id: &str) -> bool {
        self.cancelar.lock().unwrap().get(id).map(|b| b.store(true, Ordering::Relaxed)).is_some()
    }

    /// Apaga a tarefa terminada e os sons dela.
    pub fn apagar(&self, id: &str) -> Result<(), String> {
        let t = self.tarefa(id).ok_or("esta tarefa não existe")?;
        if !t.estado.terminou() {
            return Err("cancele a geração antes de apagar".into());
        }
        let pasta = self.pasta_da_tarefa(id);
        crate::voz::pacote::sumir(std::fs::remove_dir_all(&pasta), &pasta)?;
        self.tarefas.lock().unwrap().remove(id);
        Ok(())
    }
}
