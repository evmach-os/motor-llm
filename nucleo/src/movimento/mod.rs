//! Vídeo de uma pessoa → esqueleto animado (BlazePose, aqui dentro, ou o GEM-X opcional, num processo por etapa), uma tarefa por vez, com a fila, o andamento e o
//! cancelamento dos sons.
//!
//! ```text
//! tela ou gRPC ─► Movimento::criar ─► fila ─┬► pose.rs (rede.rs) ─► corpo.rs ──────────┬► esqueleto.rs ─► tarefas\<id>\movimento.glb
//!                                           └► GEM-X: detectar ─► pontos ─► corpo ─► animar ┘   (blender.rs leva ao personagem)
//! ```
//!
//! O vídeo é lido do disco e não é copiado; o que chega em bytes pelo gRPC é apagado no fim. Nada sai do computador.

pub mod blender;
mod corpo;
pub mod esqueleto;
mod extrair;
pub mod modelos;
mod pose;
mod rede;
mod seguir;
#[cfg(test)]
mod testes;

use crate::config::Padrao;
use crate::desempenho::{Desempenho, Medida};
use crate::fila::Fila;
use crate::online::chamadas;
use crate::registro::{Registro, agora_ms};
use crate::saida::Falha;
pub use crate::som::Estado;
use modelos::ModeloMovimento;
use protocolo::externo as ex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::broadcast;

/// O programa do GEM-X junta janelas até 4096 quadros a 30 por segundo.
pub const SEGUNDOS_MAX: f32 = 120.0;
const SEGUNDOS_MIN: f32 = 0.5;
/// Em bytes, pelo gRPC; por caminho não há este limite.
pub const MAX_VIDEO: usize = 60 << 20;
const FPS: std::ops::RangeInclusive<u32> = 1..=120;
pub const ARQUIVOS: [&str; 3] = ["movimento.glb", "movimento.bvh", "capa.jpg"];

/// De 0 a 1, a partir do canto de cima à esquerda da imagem.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Ponto {
    pub x: f32,
    pub y: f32,
}

/// Zero ou vazio = o padrão.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct PedidoMovimento {
    pub modelo: String,
    /// neste computador; vazio quando o vídeo veio em bytes
    pub video: String,
    pub inicio_s: f32,
    /// 0 = até o fim
    pub duracao_s: f32,
    /// da animação
    pub fps: u32,
    /// sobre quem seguir, no início do trecho; ausente = a maior pessoa
    pub pessoa: Option<Ponto>,
    pub no_lugar: bool,
    pub pes_no_chao: bool,
    /// 0 a 1
    pub suavizar: f32,
    /// emenda o fim no começo
    pub repetir: bool,
    /// da animação no Blender; vazio = o nome do arquivo
    pub nome: String,
    /// maior sai antes na fila
    pub prioridade: i32,
}

impl Default for PedidoMovimento {
    fn default() -> Self {
        Self {
            modelo: String::new(),
            video: String::new(),
            inicio_s: 0.0,
            duracao_s: 0.0,
            fps: 30,
            pessoa: None,
            no_lugar: false,
            pes_no_chao: true,
            suavizar: 0.3,
            repetir: false,
            nome: String::new(),
            prioridade: 0,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct TarefaMovimento {
    pub id: String,
    pub pedido: PedidoMovimento,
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
    /// da animação pronta
    pub quadros: u32,
    /// 0 a 1, média; baixa = pessoa cortada, longe ou escondida
    pub confianca: f32,
    pub arquivos: Vec<String>,
}

pub struct Movimento {
    pasta: PathBuf,
    registro: Arc<Registro>,
    desempenho: Arc<Desempenho>,
    tarefas: Mutex<BTreeMap<String, TarefaMovimento>>,
    cancelar: Mutex<HashMap<String, Arc<AtomicBool>>>,
    fila: Fila,
    mudancas: broadcast::Sender<TarefaMovimento>,
    ocupado: AtomicBool,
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

impl Movimento {
    pub fn abrir(dados: &Path, registro: Arc<Registro>, desempenho: Arc<Desempenho>) -> Arc<Self> {
        let pasta = dados.join("movimento");
        let mut tarefas = BTreeMap::new();
        for e in std::fs::read_dir(pasta.join("tarefas")).into_iter().flatten().flatten() {
            let Some(mut t) = std::fs::read(e.path().join("tarefa.json")).ok().and_then(|b| serde_json::from_slice::<TarefaMovimento>(&b).ok())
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
                t.erro = "o motor fechou antes de a animação ficar pronta".into();
                extrair::limpar(&e.path());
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

    pub fn assinar(&self) -> broadcast::Receiver<TarefaMovimento> {
        self.mudancas.subscribe()
    }

    /// Da mais nova para a mais antiga.
    pub fn tarefas(&self) -> Vec<TarefaMovimento> {
        let mut v: Vec<_> = self.tarefas.lock().unwrap().values().filter(|t| t.origem != crate::testar::ORIGEM).cloned().collect();
        v.sort_by(|a, b| b.criada_ms.cmp(&a.criada_ms).then(b.id.cmp(&a.id)));
        v
    }

    pub fn tarefa(&self, id: &str) -> Option<TarefaMovimento> {
        self.tarefas.lock().unwrap().get(id).cloned()
    }

    pub fn pasta_da_tarefa(&self, id: &str) -> PathBuf {
        self.pasta.join("tarefas").join(id)
    }

    /// Um arquivo da tarefa (só os que ela declara).
    pub fn arquivo(&self, id: &str, nome: &str) -> Option<PathBuf> {
        let t = self.tarefa(id)?;
        t.arquivos.iter().any(|a| a == nome).then(|| self.pasta_da_tarefa(id).join(nome)).filter(|p| p.exists())
    }

    /// O modelo que vale agora: o padrão, ou a reserva quando ele não está baixado (ou, por nível, quando nada dele cabe).
    pub fn em_uso(&self, p: &Padrao) -> Option<String> {
        [&p.modelo, &p.reserva]
            .into_iter()
            .filter(|m| !m.is_empty())
            .filter_map(|m| self.escolhas.resolver(m, || self.candidatos()))
            .find(|m| modelos::achar(m).is_some_and(|m| self.modelo_baixado(m)))
    }

    fn mudar(&self, id: &str, f: impl FnOnce(&mut TarefaMovimento)) -> Option<TarefaMovimento> {
        // grava e avisa ainda com a trava: fora dela, duas mudanças juntas podiam deixar em disco a mais velha
        let mut g = self.tarefas.lock().unwrap();
        let t = g.get_mut(id)?;
        f(t);
        let t = t.clone();
        self.gravar(&t);
        let _ = self.mudancas.send(t.clone());
        Some(t)
    }

    fn gravar(&self, t: &TarefaMovimento) {
        let pasta = self.pasta_da_tarefa(&t.id);
        let tmp = pasta.join("tarefa.json.tmp");
        if std::fs::write(&tmp, serde_json::to_vec_pretty(t).unwrap_or_default()).is_ok() {
            let _ = std::fs::rename(&tmp, pasta.join("tarefa.json"));
        }
    }

    /// Confere o pedido e troca o que veio vazio pelo padrão.
    fn completar(&self, mut q: PedidoMovimento, em_bytes: Option<&[u8]>) -> Result<(PedidoMovimento, &'static ModeloMovimento), Falha> {
        let m = if q.modelo.is_empty() {
            modelos::MODELOS.iter().find(|m| self.modelo_baixado(m)).unwrap_or(&modelos::MODELOS[0])
        } else {
            modelos::achar(&q.modelo).ok_or_else(|| invalido(format!("modelo de movimento desconhecido: \"{}\"", q.modelo)))?
        };
        q.modelo = m.id.into();
        q.fps = if q.fps == 0 { 30 } else { q.fps };
        if !FPS.contains(&q.fps) {
            return Err(invalido(format!("quadros por segundo da animação: de {} a {}", FPS.start(), FPS.end())));
        }
        if !(0.0..=1.0).contains(&q.suavizar) {
            return Err(invalido("a suavização vai de 0 a 1"));
        }
        if q.pessoa.is_some_and(|p| !(0.0..=1.0).contains(&p.x) || !(0.0..=1.0).contains(&p.y)) {
            return Err(invalido("o ponto da pessoa vai de 0 a 1 na largura e na altura"));
        }
        if !q.inicio_s.is_finite() || q.inicio_s < 0.0 || !q.duracao_s.is_finite() || q.duracao_s < 0.0 {
            return Err(invalido("o trecho do vídeo não é válido"));
        }
        let ruim = |e: String| Falha::nova(ex::CodigoErro::MidiaInvalida, e);
        q.video = q.video.trim().into();
        match em_bytes {
            Some(b) if b.len() > MAX_VIDEO => return Err(ruim("o vídeo passa de 60 MB: mande o caminho do arquivo".into())),
            Some(b) if crate::midia::tipo(b).is_none() => return Err(ruim("isto não é um vídeo MP4, MOV, WebM ou MKV".into())),
            Some(_) if !q.video.is_empty() => return Err(invalido("mande o vídeo ou o caminho dele, não os dois")),
            Some(_) => {}
            None if q.video.is_empty() => return Err(invalido("escolha um vídeo")),
            None => {
                let i = crate::midia::informacoes(Path::new(&q.video)).map_err(ruim)?;
                conferir_trecho(&mut q, i.duracao_s as f32)?;
            }
        }
        q.nome = q.nome.trim().chars().filter(|c| !c.is_control()).take(60).collect();
        if q.nome.is_empty() {
            q.nome = Path::new(&q.video).file_stem().map(|s| s.to_string_lossy().chars().take(60).collect()).unwrap_or_default();
        }
        if q.nome.is_empty() {
            q.nome = "Movimento".into();
        }
        Ok((q, m))
    }

    /// Cria a tarefa e volta na hora; o andamento chega por `assinar` (ou por `tarefa`). `video`: quando não há caminho.
    pub fn criar(self: &Arc<Self>, q: PedidoMovimento, video: Option<Vec<u8>>, origem: &str) -> Result<TarefaMovimento, Falha> {
        let (mut q, m) = self.completar(q, video.as_deref())?;
        if !self.modelo_baixado(m) && !self.comando_de_teste() {
            return Err(Falha::nova(ex::CodigoErro::ModeloIndisponivel, format!("o {} não está baixado: baixe na tela Modelos", m.nome))
                .com_motivo("modelo_ausente"));
        }
        let id = format!("mov-{}", chamadas::novo_id());
        let pasta = self.pasta_da_tarefa(&id);
        std::fs::create_dir_all(&pasta).map_err(|e| Falha::interna(format!("não deu para gravar a tarefa em {}: {e}", pasta.display())))?;
        if let Some(b) = video {
            let entrada = pasta.join(extrair::ENTRADA);
            let r = std::fs::write(&entrada, b)
                .map_err(|e| Falha::interna(format!("não deu para gravar o vídeo: {e}")))
                .and_then(|()| crate::midia::informacoes(&entrada).map_err(|e| Falha::nova(ex::CodigoErro::MidiaInvalida, e)))
                .and_then(|i| conferir_trecho(&mut q, i.duracao_s as f32));
            if let Err(f) = r {
                let _ = std::fs::remove_dir_all(&pasta);
                return Err(f);
            }
        }
        let t = TarefaMovimento {
            id: id.clone(),
            pedido: q,
            origem: origem.into(),
            etapa: "na fila".into(),
            criada_ms: agora_ms() as u64,
            ..Default::default()
        };
        self.gravar(&t);
        self.tarefas.lock().unwrap().insert(id, t.clone());
        let _ = self.mudancas.send(t.clone());
        self.comecar(&t);
        Ok(t)
    }

    fn comecar(self: &Arc<Self>, t: &TarefaMovimento) {
        let bandeira = Arc::new(AtomicBool::new(false));
        self.cancelar.lock().unwrap().insert(t.id.clone(), bandeira.clone());
        self.fila.entrar(&t.id, t.pedido.prioridade);
        let (eu, nome) = (self.clone(), t.id.clone());
        let feito = std::thread::Builder::new().name(format!("movimento {nome}")).spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| eu.rodar(&nome, &bandeira)));
            eu.terminar(&nome, r.unwrap_or_else(|_| Err(Falha::interna("a extração do movimento falhou"))));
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
            Some(t) => self.extrair(t, &parar),
            None => Err(Falha::interna("a tarefa sumiu")),
        }));
        self.ocupado.store(false, Ordering::SeqCst);
        let r = r.unwrap_or_else(|_| Err(Falha::interna("a extração do movimento falhou")));
        if let Some(t) = t {
            self.medir(&t, &r, t0);
        }
        r
    }

    fn terminar(&self, id: &str, r: Result<(), Falha>) {
        self.cancelar.lock().unwrap().remove(id);
        self.fila.sair(id);
        extrair::limpar(&self.pasta_da_tarefa(id));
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
            self.registro.publicar(json!({ "tipo": "movimento", "tarefa": t.id, "estado": t.estado.nome(), "modelo": t.pedido.modelo }));
        }
    }

    fn medir(&self, t: &TarefaMovimento, r: &Result<(), Falha>, t0: Instant) {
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
            modelo: format!("{} (movimento)", modelos::achar(&t.pedido.modelo).map_or(t.pedido.modelo.as_str(), |m| m.nome)),
            dispositivo: if modelos::achar(&t.pedido.modelo).is_some_and(ModeloMovimento::livre) { "cpu" } else { "vulkan" }.into(),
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

    /// Apaga a tarefa terminada e a animação dela. O vídeo da pessoa e o que já foi levado ao Blender ficam.
    pub fn apagar(&self, id: &str) -> Result<(), String> {
        let t = self.tarefa(id).ok_or("esta tarefa não existe")?;
        if !t.estado.terminou() {
            return Err("cancele a extração antes de apagar".into());
        }
        let pasta = self.pasta_da_tarefa(id);
        crate::voz::pacote::sumir(std::fs::remove_dir_all(&pasta), &pasta)?;
        self.tarefas.lock().unwrap().remove(id);
        Ok(())
    }

    /// Um quadro do vídeo em JPEG, para a pessoa clicar em quem seguir, com a duração do arquivo.
    pub fn quadro(video: &str, t_s: f64) -> Result<Vec<u8>, String> {
        let q = crate::midia::abrir(Path::new(video), t_s, 0.2, 30, 960)?.next().ok_or("o vídeo acaba antes deste ponto")??;
        jpeg(&q.imagem().ok_or("o quadro veio cortado")?)
    }
}

fn jpeg(i: &image::RgbImage) -> Result<Vec<u8>, String> {
    let mut b = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut b, 85).encode_image(i).map_err(|e| format!("a imagem não foi gravada: {e}"))?;
    Ok(b)
}

/// Deixa a duração por extenso e confere o limite. Um trecho nunca é cortado em silêncio.
fn conferir_trecho(q: &mut PedidoMovimento, video_s: f32) -> Result<(), Falha> {
    let resta = video_s - q.inicio_s;
    if resta < SEGUNDOS_MIN {
        return Err(invalido(format!("o trecho começa depois do fim do vídeo, ou tem menos de {SEGUNDOS_MIN} s").replace('.', ",")));
    }
    let d = if q.duracao_s == 0.0 { resta } else { q.duracao_s.min(resta) };
    if d < SEGUNDOS_MIN {
        return Err(invalido("o trecho precisa ter pelo menos meio segundo"));
    }
    if d > SEGUNDOS_MAX {
        return Err(invalido(format!("o trecho tem {d:.0} s e o máximo é {SEGUNDOS_MAX:.0} s: escolha um trecho mais curto")));
    }
    q.duracao_s = d;
    Ok(())
}
