//! Modelos 3D: texto → 3D, imagem → 3D e texturização, por API (Tripo, Meshy, fal) ou neste
//! computador (TripoSR e TRELLIS.2).
//! A comparação, as licenças e a escolha estão em `docs/3D.md`.
//!
//! Uma TAREFA é longa e (nas APIs) paga: roda numa thread própria, fica gravada a cada mudança em
//! `dados\3d\tarefas\<id>\` e sobrevive ao fechamento do motor — com o id do provedor guardado, o resultado se busca
//! depois sem pagar de novo.
//!
//! O consentimento é o MESMO dos modelos online e é conferido antes de cada pedido de rede, inclusive no meio de uma
//! tarefa: sem ele, nem o prompt nem a imagem saem daqui. O executor local não usa a rede e não precisa dele.
//!
//! ```text
//! mod.rs ── tarefas, arquivos, andamento      provedores.rs ── o que cada API faz, cobra e responde
//! malha (outro crate) ── otimiza para jogo
//! local.rs ── gera neste computador            modelos.rs ── baixar, conferir e remover os modelos locais
//! cabelo.rs ── cabelo em tiras, pelo Blender da pessoa
//! glb.rs ── confere o .glb e tira as texturas  previa.rs ── o desenho da lista
//! ```

pub mod cabelo;
pub mod glb;
pub mod local;
pub mod modelos;
mod previa;
pub mod provedores;
#[cfg(test)]
mod testes;

use crate::desempenho::{Desempenho, Medida};
use crate::online::chamadas::{self, Chamada, Conteudo, EventoFluxo, Marco, Medidas};
use crate::online::http::{self, CorpoHttp, ErroOnline};
use crate::online::{Online, segredos};
use crate::registro::{Registro, agora_ms};
use crate::saida::Falha;
pub use malha::Uso;
use protocolo::externo as ex;
use provedores::{Chamada3d, Corpo, Provedor3d};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::broadcast;

pub const LOCAL: &str = "local";
/// Tarefas por API ao mesmo tempo (o local é sempre uma: a máquina é uma só).
const MAX_SIMULTANEAS: usize = 3;
const PRAZO: Duration = Duration::from_secs(60 * 60);
pub const MAX_ENTRADA: usize = 100 << 20;
const MAX_BAIXAR: u64 = 600 << 20;
const LADO_MAXIMO: u32 = 2048;
/// Respostas guardadas na depuração (uma consulta a cada 3 s soma centenas).
const MAX_RESPOSTAS: usize = 40;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tipo {
    #[default]
    Texto,
    Imagem,
    Textura,
    /// uma malha pronta e a imagem dela → a mesma forma, com a superfície e a textura refeitas (só neste computador)
    Refino,
    /// um modelo pronto → outro igual aos olhos e muito mais leve, para jogo (sem IA, no processador)
    Otimizar,
    /// uma peça pronta que é só o cabelo → tiras com transparência e ossos, para jogo (sem IA, no Blender da pessoa)
    Cabelo,
}

impl Tipo {
    /// Sai de outra peça, sem IA: não precisa de modelo baixado, e não serve de partida para outra versão.
    pub fn derivado(self) -> bool {
        matches!(self, Tipo::Otimizar | Tipo::Cabelo)
    }

    pub fn nome(self) -> &'static str {
        match self {
            Tipo::Texto => "texto",
            Tipo::Imagem => "imagem",
            Tipo::Textura => "textura",
            Tipo::Refino => "refino",
            Tipo::Otimizar => "otimizar",
            Tipo::Cabelo => "cabelo",
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Pedido3d {
    pub tipo: Tipo,
    /// tripo | meshy | fal | local
    pub provedor: String,
    /// vazio = o padrão do provedor; ao otimizar, quem fez a original (`provedor:modelo` se não foi aqui)
    pub modelo: String,
    pub prompt: String,
    /// gera textura (na texturização, sempre)
    pub textura: bool,
    pub pbr: bool,
    /// textura/resolução melhor, mais cara
    pub alta: bool,
    /// triângulos (aproximado); ausente = o provedor decide
    pub faces: Option<u32>,
    pub semente: Option<u32>,
    /// maior sai antes na fila deste computador
    pub prioridade: i32,
    /// ao otimizar: de que distância o objeto será visto
    pub uso: Uso,
    /// ao otimizar: quanto a imagem precisa ficar igual à original, de 0 a 1; ausente = [`SEMELHANCA`]
    pub semelhanca: Option<f32>,
    /// no cabelo em tiras: quantas e quão finas
    pub detalhe: cabelo::Detalhe,
}

/// O que se pede sem escolher: a diferença não se vê, e a malha cai umas 50 vezes.
pub const SEMELHANCA: f32 = 0.995;

/// O que a otimização conseguiu, comparada com a original.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Otimizacao {
    pub antes_triangulos: u64,
    pub antes_bytes: u64,
    /// lado das texturas, antes e depois
    pub antes_textura: u32,
    pub textura: u32,
    /// de 0 a 1, por fotos dos mesmos ângulos com a mesma luz
    pub imagem: f32,
    pub contorno: f32,
    /// o ponto da superfície que mais saiu do lugar, em fração do maior lado
    pub desvio: f32,
    /// `false` = nem no máximo de triângulos ([`malha::MAXIMO`], ou três quartos da original) chegou na semelhança pedida
    pub alcancou: bool,
}

/// Os outros ângulos do objeto e o azimute de cada um, em graus. "direita" é o lado que fica à direita de quem olha a frente.
pub const VISTAS: [(&str, u32); 3] = [("direita", 90), ("costas", 180), ("esquerda", 270)];

/// Os arquivos como chegaram. A `imagem` é a frente quando há `vistas`.
#[derive(Clone, Debug, Default)]
pub struct Arquivos {
    pub imagem: Option<Vec<u8>>,
    pub malha: Option<Vec<u8>>,
    /// nome em [`VISTAS`] → imagem
    pub vistas: BTreeMap<String, Vec<u8>>,
}

/// Os arquivos do pedido, já conferidos e limpos.
#[derive(Clone, Default)]
pub struct Entrada {
    /// PNG recodificado aqui (sem os metadados da foto)
    pub imagem: Option<Arc<Vec<u8>>>,
    /// `.glb`
    pub malha: Option<Arc<Vec<u8>>>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Custo {
    pub creditos: Option<f64>,
    pub usd: Option<f64>,
    /// "tabela" | "estimado pelo provedor" | "reservado" | "informado"
    pub origem: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Estado {
    #[default]
    NaFila,
    Enviando,
    Gerando,
    Baixando,
    Pronta,
    Erro,
    Cancelada,
    /// o motor fechou no meio; com a referência do provedor, dá para buscar o resultado
    Interrompida,
}

impl Estado {
    pub fn terminou(self) -> bool {
        matches!(self, Estado::Pronta | Estado::Erro | Estado::Cancelada | Estado::Interrompida)
    }
    pub fn nome(self) -> &'static str {
        match self {
            Estado::NaFila => "na_fila",
            Estado::Enviando => "enviando",
            Estado::Gerando => "gerando",
            Estado::Baixando => "baixando",
            Estado::Pronta => "pronta",
            Estado::Erro => "erro",
            Estado::Cancelada => "cancelada",
            Estado::Interrompida => "interrompida",
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Tarefa3d {
    pub id: String,
    pub pedido: Pedido3d,
    /// painel | grpc:<cliente>
    pub origem: String,
    pub estado: Estado,
    /// 0 a 1; `None` = o provedor não informa
    pub progresso: Option<f32>,
    pub etapa: String,
    pub erro: String,
    pub motivo: String,
    pub criada_ms: u64,
    pub fim_ms: u64,
    /// o preço mostrado antes de gerar
    pub estimativa: Option<Custo>,
    /// o que o provedor disse que cobrou
    pub custo: Option<Custo>,
    /// a tarefa no provedor
    pub referencia: Option<Value>,
    /// nomes na pasta da tarefa: modelo.glb, previa.png, textura-*.png, entrada.png, entrada.glb
    pub arquivos: Vec<String>,
    pub resumo: Option<glb::Resumo>,
    pub bytes: u64,
    pub otimizacao: Option<Otimizacao>,
    pub tiras: Option<cabelo::Tiras>,
}

impl Tarefa3d {
    /// Dá para refazer no 1024 mantendo a forma? Só o que foi feito aqui a partir de imagem, num modelo menor.
    pub fn pode_aperfeicoar(&self) -> bool {
        self.estado == Estado::Pronta && self.pedido.provedor == LOCAL && self.pedido.tipo == Tipo::Imagem && self.pedido.modelo != modelos::TRELLIS_1024
    }

    /// Vale para qualquer peça pronta, menos a que já é a versão leve.
    pub fn pode_otimizar(&self) -> bool {
        self.estado == Estado::Pronta && !self.pedido.tipo.derivado()
    }

    /// Quem sabe se a peça é um cabelo é a pessoa; aqui, só que ela é uma original.
    pub fn pode_virar_tiras(&self) -> bool {
        self.pode_otimizar()
    }

    pub fn pode_retomar(&self) -> bool {
        self.referencia.is_some() && matches!(self.estado, Estado::Interrompida | Estado::Erro) && self.pedido.provedor != LOCAL
    }
}

pub struct Tresd {
    pasta: PathBuf,
    online: Arc<Online>,
    registro: Arc<Registro>,
    desempenho: Arc<Desempenho>,
    tarefas: Mutex<BTreeMap<String, Tarefa3d>>,
    cancelar: Mutex<HashMap<String, Arc<AtomicBool>>>,
    mudancas: broadcast::Sender<Tarefa3d>,
    ativas: AtomicUsize,
    local_ocupado: AtomicBool,
    /// as que esperam a vez neste computador
    fila_local: crate::fila::Fila,
    /// os downloads dos modelos locais, pelo id
    baixando: Mutex<HashMap<&'static str, modelos::Baixando>>,
    /// entre uma consulta e outra
    intervalo: Mutex<Duration>,
}

fn invalido(m: impl Into<String>) -> Falha {
    Falha::nova(ex::CodigoErro::PedidoInvalido, m)
}

/// `local`, `provedor` ou `provedor:modelo` → os dois (modelo vazio = o do provedor).
pub fn separar(nome: &str) -> (String, String) {
    let (p, m) = nome.split_once(':').unwrap_or((nome, ""));
    (p.into(), m.into())
}

/// O nome serve como padrão da função 3D?
pub fn conferir_nome(nome: &str) -> Result<(), String> {
    let (p, m) = separar(nome);
    if nome == LOCAL || provedores::provedor(&p).is_some_and(|x| (m.is_empty() && !nome.contains(':')) || (!m.is_empty() && x.modelo(&m).is_some())) {
        return Ok(());
    }
    let ids: Vec<&str> = provedores::PROVEDORES.iter().map(|p| p.id).chain([LOCAL]).collect();
    Err(format!("modelo 3D desconhecido: \"{nome}\" (use {} ou provedor:modelo)", ids.join(", ")))
}

/// O id vira nome de pasta: só o que `novo_id` gera.
fn id_valido(id: &str) -> bool {
    !id.is_empty() && id.len() < 80 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// Decodifica a imagem e a recodifica em PNG: confere que é imagem, limita o tamanho e deixa para trás os metadados
/// (local, câmera, autor). A transparência fica: é ela que separa o objeto do fundo.
pub fn preparar_imagem(b: &[u8]) -> Result<Vec<u8>, String> {
    if b.len() > MAX_ENTRADA {
        return Err("a imagem é grande demais (até 100 MB)".into());
    }
    let mut leitor = image::ImageReader::new(std::io::Cursor::new(b)).with_guessed_format().map_err(|e| format!("a imagem não abre: {e}"))?;
    let mut limites = image::Limits::default();
    limites.max_image_width = Some(16_384);
    limites.max_image_height = Some(16_384);
    leitor.limits(limites);
    let img = leitor.decode().map_err(|e| format!("a imagem não abre ({e}); use PNG, JPEG ou WebP"))?;
    if img.width() < 64 || img.height() < 64 {
        return Err(format!("a imagem é pequena demais ({} × {}): use pelo menos 64 × 64, de preferência 512 ou mais", img.width(), img.height()));
    }
    let img = if img.width().max(img.height()) > LADO_MAXIMO {
        img.resize(LADO_MAXIMO, LADO_MAXIMO, image::imageops::FilterType::Lanczos3)
    } else {
        img
    };
    let mut saida = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(img.to_rgba8()).write_to(&mut saida, image::ImageFormat::Png).map_err(|e| format!("a imagem não pôde ser convertida: {e}"))?;
    Ok(saida.into_inner())
}

/// O que uma tarefa por API vai juntando para a depuração.
struct Rastro {
    inicio: Instant,
    c: Chamada,
    k: Conteudo,
    conteudo: bool,
    pedidos: u32,
}

impl Rastro {
    fn marco(&mut self, nome: impl Into<String>) {
        self.c.linha_do_tempo.push(Marco { nome: nome.into(), ms: self.inicio.elapsed().as_secs_f64() * 1000.0 });
    }
}

/// Os endereços assinados das respostas dão acesso aos arquivos: a assinatura não fica na depuração.
fn sem_assinaturas(v: &Value) -> Value {
    match v {
        Value::String(s) if s.starts_with("http") && s.contains('?') => json!(format!("{}?***", s.split('?').next().unwrap_or_default())),
        Value::Array(a) => Value::Array(a.iter().map(sem_assinaturas).collect()),
        Value::Object(o) => Value::Object(o.iter().map(|(k, x)| (k.clone(), sem_assinaturas(x))).collect()),
        _ => v.clone(),
    }
}

impl Tresd {
    pub fn abrir(dados: &Path, online: Arc<Online>, registro: Arc<Registro>, desempenho: Arc<Desempenho>) -> Arc<Self> {
        let pasta = dados.join("3d");
        let mut tarefas = BTreeMap::new();
        for e in std::fs::read_dir(pasta.join("tarefas")).into_iter().flatten().flatten() {
            let Some(mut t) = std::fs::read(e.path().join("tarefa.json")).ok().and_then(|b| serde_json::from_slice::<Tarefa3d>(&b).ok()) else { continue };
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
                t.erro = if t.pode_retomar() {
                    "o motor fechou no meio; a tarefa segue no provedor: busque o resultado".into()
                } else {
                    "o motor fechou antes de a tarefa terminar".into()
                };
            }
            tarefas.insert(t.id.clone(), t);
        }
        Arc::new(Self {
            pasta,
            online,
            registro,
            desempenho,
            tarefas: Mutex::new(tarefas),
            cancelar: Mutex::default(),
            mudancas: broadcast::channel(1024).0,
            ativas: AtomicUsize::new(0),
            local_ocupado: AtomicBool::new(false),
            fila_local: crate::fila::Fila::default(),
            baixando: Mutex::default(),
            intervalo: Mutex::new(Duration::from_secs(3)),
        })
    }

    #[doc(hidden)]
    pub fn com_intervalo(&self, d: Duration) {
        *self.intervalo.lock().unwrap() = d;
    }

    /// O que gera agora: o principal, ou a reserva quando ele não está pronto (sem aceite, chave ou instalação).
    pub fn em_uso(&self, p: &crate::config::Padrao) -> Option<String> {
        let pronto = |nome: &str| match provedores::provedor(&separar(nome).0) {
            Some(x) => self.exigir(x).is_ok(),
            None => nome == LOCAL && modelos::todos().iter().any(|m| self.local_pronto(m).is_ok()),
        };
        [&p.modelo, &p.reserva].into_iter().find(|m| !m.is_empty() && pronto(m)).cloned()
    }

    /// Um modelo 3D está sendo gerado neste computador agora?
    pub fn gerando_aqui(&self) -> bool {
        self.local_ocupado.load(Ordering::SeqCst)
    }

    pub fn pasta(&self) -> &Path {
        &self.pasta
    }

    pub fn assinar(&self) -> broadcast::Receiver<Tarefa3d> {
        self.mudancas.subscribe()
    }

    /// Da mais nova para a mais antiga.
    pub fn tarefas(&self) -> Vec<Tarefa3d> {
        let mut v: Vec<Tarefa3d> = self.tarefas.lock().unwrap().values().filter(|t| t.origem != crate::testar::ORIGEM).cloned().collect();
        v.sort_by(|a, b| b.criada_ms.cmp(&a.criada_ms).then(b.id.cmp(&a.id)));
        v
    }

    pub fn tarefa(&self, id: &str) -> Option<Tarefa3d> {
        self.tarefas.lock().unwrap().get(id).cloned()
    }

    fn pasta_da_tarefa(&self, id: &str) -> PathBuf {
        self.pasta.join("tarefas").join(id)
    }

    /// Um arquivo da tarefa (só os que ela declara).
    pub fn arquivo(&self, id: &str, nome: &str) -> Option<PathBuf> {
        let t = self.tarefa(id)?;
        t.arquivos.iter().any(|a| a == nome).then(|| self.pasta_da_tarefa(id).join(nome)).filter(|p| p.exists())
    }

    fn mudar(&self, id: &str, f: impl FnOnce(&mut Tarefa3d)) -> Option<Tarefa3d> {
        // grava e avisa ainda com a trava: fora dela, duas mudanças juntas podiam deixar em disco a mais velha (sem a
        // referência de uma tarefa já paga)
        let mut g = self.tarefas.lock().unwrap();
        let t = g.get_mut(id)?;
        f(t);
        let t = t.clone();
        self.gravar(&t);
        let _ = self.mudancas.send(t.clone());
        Some(t)
    }

    fn gravar(&self, t: &Tarefa3d) {
        let pasta = self.pasta_da_tarefa(&t.id);
        let texto = segredos::mascarar_json(&serde_json::to_value(t).unwrap_or_default());
        let tmp = pasta.join("tarefa.json.tmp");
        if std::fs::write(&tmp, serde_json::to_vec_pretty(&texto).unwrap_or_default()).is_ok() {
            let _ = std::fs::rename(&tmp, pasta.join("tarefa.json"));
        }
    }

    // ─── conferir e estimar ──────────────────────────────────────────────────────────────────────

    /// Confere o pedido e prepara os arquivos. Nada sai do computador aqui.
    pub fn preparar(&self, q: &Pedido3d, imagem: Option<&[u8]>, malha: Option<&[u8]>) -> Result<Entrada, Falha> {
        self.conferir(q, imagem.is_some(), malha.is_some())?;
        let midia = |m: String| Falha::nova(ex::CodigoErro::MidiaInvalida, m);
        let imagem = imagem.map(preparar_imagem).transpose().map_err(midia)?.map(Arc::new);
        let malha = match malha {
            Some(m) if m.len() > MAX_ENTRADA => return Err(midia("o modelo é grande demais (até 100 MB)".into())),
            Some(m) => {
                glb::conferir(m).map_err(midia)?;
                Some(Arc::new(m.to_vec()))
            }
            None => None,
        };
        Ok(Entrada { imagem, malha })
    }

    /// Os outros ângulos, limpos como a imagem: (nome do arquivo, PNG).
    fn preparar_vistas(&self, q: &Pedido3d, vistas: &BTreeMap<String, Vec<u8>>) -> Result<Vec<(String, Vec<u8>)>, Falha> {
        if vistas.is_empty() {
            return Ok(Vec::new());
        }
        if let Some(n) = vistas.keys().find(|n| !VISTAS.iter().any(|v| v.0 == *n)) {
            return Err(invalido(format!("ângulo desconhecido: \"{n}\" (use direita, costas ou esquerda)")));
        }
        if q.provedor != LOCAL || !matches!(q.tipo, Tipo::Imagem | Tipo::Refino) || !self.modelo_local(q)?.trellis() {
            return Err(invalido("mais de uma foto só funciona no TRELLIS.2 deste computador, de imagem para 3D"));
        }
        vistas
            .iter()
            .map(|(n, b)| preparar_imagem(b).map(|b| (format!("entrada-{n}.png"), b)).map_err(|m| Falha::nova(ex::CodigoErro::MidiaInvalida, format!("foto {n}: {m}"))))
            .collect()
    }

    fn conferir(&self, q: &Pedido3d, tem_imagem: bool, tem_malha: bool) -> Result<(), Falha> {
        let nada = |p: &str| p.trim().is_empty();
        match q.tipo {
            Tipo::Texto if nada(&q.prompt) => return Err(invalido("descreva o objeto que você quer")),
            Tipo::Imagem if !tem_imagem => return Err(invalido("falta a imagem do objeto")),
            Tipo::Textura if !tem_malha => return Err(invalido("falta o modelo .glb para texturizar")),
            Tipo::Refino if !tem_malha || !tem_imagem => return Err(invalido("para aperfeiçoar, faltam o modelo .glb e a imagem dele")),
            Tipo::Otimizar if !tem_malha => return Err(invalido("falta o modelo .glb para otimizar")),
            Tipo::Cabelo if !tem_malha => return Err(invalido("falta o cabelo em .glb para fazer as tiras")),
            Tipo::Cabelo if q.provedor != LOCAL => return Err(invalido("as tiras de cabelo só saem neste computador")),
            Tipo::Otimizar if q.provedor != LOCAL => return Err(invalido("otimizar só funciona neste computador")),
            Tipo::Otimizar if q.semelhanca.is_some_and(|s| !(0.9..=0.9999).contains(&s)) => return Err(invalido("semelhança: de 90% a 99,99%")),
            Tipo::Refino if q.provedor != LOCAL => return Err(invalido("aperfeiçoar só funciona neste computador")),
            Tipo::Textura if !tem_imagem && nada(&q.prompt) => return Err(invalido("diga como é a textura: um texto ou uma imagem de referência")),
            _ => {}
        }
        if q.faces.is_some_and(|f| !(500..=2_000_000).contains(&f)) {
            return Err(invalido("triângulos: de 500 a 2.000.000"));
        }
        if q.provedor == LOCAL {
            return self.conferir_local(q, tem_imagem);
        }
        let p = provedores::provedor(&q.provedor).ok_or_else(|| {
            let ids: Vec<&str> = provedores::PROVEDORES.iter().map(|p| p.id).chain([LOCAL]).collect();
            invalido(format!("provedor 3D desconhecido: \"{}\" (use {})", q.provedor, ids.join(", ")))
        })?;
        let m = p.modelo(&q.modelo).ok_or_else(|| invalido(format!("{}: modelo desconhecido \"{}\"", p.nome, q.modelo)))?;
        if !m.faz(q.tipo) {
            return Err(invalido(format!("{} ({}) não faz {}", p.nome, m.id, if q.tipo == Tipo::Textura { "texturização" } else { "3D a partir de texto" })));
        }
        if p.id == "fal" && !tem_imagem {
            return Err(invalido("na fal, a texturização precisa de uma imagem de referência"));
        }
        if p.prompt_max > 0 && q.prompt.chars().count() > p.prompt_max {
            return Err(invalido(format!("{}: a descrição pode ter até {} caracteres (tem {})", p.nome, p.prompt_max, q.prompt.chars().count())));
        }
        Ok(())
    }

    /// Quanto deve custar, antes de gerar: a estimativa do provedor (se ele tem e já há aceite e chave) ou a tabela
    /// publicada. O modelo local não custa nada.
    pub fn estimar(&self, q: &Pedido3d) -> Result<Option<Custo>, Falha> {
        self.conferir(&Pedido3d { prompt: "x".into(), ..q.clone() }, true, true)?;
        let Some(p) = provedores::provedor(&q.provedor) else { return Ok(None) };
        let base = self.online.url_de(p.id, p.url_padrao);
        if let (Ok(chave), Some(c)) = (self.exigir(p), provedores::estimativa(p, &base, q))
            && let Ok(v) = self.pedir_json(&c, p, &chave)
            && let Some(custo) = provedores::ler_estimativa(&v)
        {
            return Ok(Some(custo));
        }
        Ok(provedores::custo_de_tabela(p, q))
    }

    pub fn saldo(&self, provedor: &str) -> Result<Option<Custo>, Falha> {
        let p = provedores::provedor(provedor).ok_or_else(|| invalido(format!("provedor 3D desconhecido: {provedor}")))?;
        let chave = self.exigir(p)?;
        let v = self.pedir_json(&provedores::saldo(p, &self.online.url_de(p.id, p.url_padrao)), p, &chave).map_err(|e| e.falha(p.nome))?;
        Ok(provedores::ler_saldo(p, &v))
    }

    /// O aceite e a chave: a porta de tudo o que sai do computador.
    fn exigir(&self, p: &Provedor3d) -> Result<String, Falha> {
        self.online.exigir_consentimento()?;
        self.online.chave(p.id).ok_or_else(|| {
            Falha::nova(ex::CodigoErro::ProvedorOnline, format!("{}: sem chave configurada (tela Modelos › Online)", p.nome)).com_motivo("sem_chave")
        })
    }

    fn pedir_json(&self, c: &Chamada3d, p: &Provedor3d, chave: &str) -> Result<Value, ErroOnline> {
        let r = enviar(c, &provedores::cabecalhos(p, chave), chave, Instant::now(), &|| !self.online.aceito(), &mut |_| {})?;
        serde_json::from_slice(&r.corpo).map_err(|_| ErroOnline::novo(r.status, "provedor", "resposta que não é JSON"))
    }

    // ─── a tarefa ────────────────────────────────────────────────────────────────────────────────

    /// Cria a tarefa e começa. Volta na hora; o andamento chega por `assinar` (ou por `tarefa`).
    pub fn criar(self: &Arc<Self>, q: Pedido3d, imagem: Option<&[u8]>, malha: Option<&[u8]>, origem: &str) -> Result<Tarefa3d, Falha> {
        self.criar_com(q, &Arquivos { imagem: imagem.map(<[u8]>::to_vec), malha: malha.map(<[u8]>::to_vec), ..Default::default() }, origem)
    }

    /// Refaz no 1024 uma peça já gerada aqui, com as mesmas fotos. A original fica como está.
    pub fn aperfeicoar(self: &Arc<Self>, id: &str, origem: &str) -> Result<Tarefa3d, Falha> {
        let t = self.tarefa(id).ok_or_else(|| invalido("esta tarefa 3D não existe"))?;
        if !t.pode_aperfeicoar() {
            return Err(invalido("só dá para aperfeiçoar uma peça pronta, feita neste computador a partir de imagem com um modelo menor que o TRELLIS.2 1024"));
        }
        let ler = |nome: &str| match self.arquivo(id, nome) {
            Some(p) => std::fs::read(&p).map(Some).map_err(|e| Falha::interna(format!("não deu para ler {}: {e}", p.display()))),
            None => Ok(None),
        };
        let mut a = Arquivos { imagem: ler("entrada.png")?, malha: ler("modelo.glb")?, ..Default::default() };
        for (nome, _) in VISTAS {
            if let Some(b) = ler(&format!("entrada-{nome}.png"))? {
                a.vistas.insert(nome.into(), b);
            }
        }
        let q = Pedido3d {
            tipo: Tipo::Refino,
            modelo: modelos::TRELLIS_1024.into(),
            // o TripoSR não tem a opção: vale a textura
            textura: t.pedido.textura || modelos::e_triposr(&t.pedido.modelo),
            // o mínimo do TRELLIS.2
            faces: t.pedido.faces.map(|f| f.max(1000)),
            ..t.pedido
        };
        self.criar_com(q, &a, origem)
    }

    /// Faz a versão leve de uma peça pronta. A original fica como está.
    pub fn otimizar(self: &Arc<Self>, id: &str, uso: Uso, semelhanca: Option<f32>, origem: &str) -> Result<Tarefa3d, Falha> {
        let t = self.tarefa(id).ok_or_else(|| invalido("esta tarefa 3D não existe"))?;
        if !t.pode_otimizar() {
            return Err(invalido("só dá para otimizar uma peça pronta que ainda não seja uma versão leve: parta da original"));
        }
        let caminho = self.arquivo(id, "modelo.glb").ok_or_else(|| invalido("o modelo desta tarefa não está mais na pasta"))?;
        let glb = std::fs::read(&caminho).map_err(|e| Falha::interna(format!("não deu para ler {}: {e}", caminho.display())))?;
        // de onde a peça veio segue junto: a licença dela continua valendo
        let modelo = if t.pedido.provedor == LOCAL { t.pedido.modelo } else { format!("{}:{}", t.pedido.provedor, t.pedido.modelo) };
        self.criar_otimizacao(glb, &t.pedido.prompt, modelo, uso, semelhanca, origem)
    }

    /// O mesmo, com um `.glb` da pessoa. `nome` só aparece na lista.
    pub fn otimizar_arquivo(self: &Arc<Self>, glb: Vec<u8>, nome: &str, uso: Uso, semelhanca: Option<f32>, origem: &str) -> Result<Tarefa3d, Falha> {
        self.criar_otimizacao(glb, nome, String::new(), uso, semelhanca, origem)
    }

    fn criar_otimizacao(self: &Arc<Self>, glb: Vec<u8>, nome: &str, modelo: String, uso: Uso, semelhanca: Option<f32>, origem: &str) -> Result<Tarefa3d, Falha> {
        let q = Pedido3d { tipo: Tipo::Otimizar, provedor: LOCAL.into(), modelo, prompt: nome.into(), uso, semelhanca, ..Default::default() };
        self.criar_com(q, &Arquivos { malha: Some(glb), ..Default::default() }, origem)
    }

    pub fn criar_com(self: &Arc<Self>, q: Pedido3d, a: &Arquivos, origem: &str) -> Result<Tarefa3d, Falha> {
        let r = self.criar_conferida(q.clone(), a, origem);
        // a recusa por falta de aceite aparece na Depuração, como nos modelos de conversa
        if let Err(f) = &r
            && f.codigo == ex::CodigoErro::ConsentimentoOnline
        {
            self.desempenho.guardar(Medida {
                inicio_unix_ms: agora_ms() as u64,
                pedido_id: "3d".into(),
                origem: origem.into(),
                modelo: if q.modelo.is_empty() { q.provedor.clone() } else { format!("{}:{}", q.provedor, q.modelo) },
                provedor: q.provedor.clone(),
                resultado: "sem_aceite".into(),
                motivo: f.motivo.clone(),
                erro: f.mensagem.clone(),
                ..Default::default()
            });
        }
        r
    }

    fn criar_conferida(self: &Arc<Self>, mut q: Pedido3d, a: &Arquivos, origem: &str) -> Result<Tarefa3d, Falha> {
        // o aceite primeiro: sem ele, nada mais importa
        if let Some(p) = provedores::provedor(&q.provedor) {
            self.exigir(p)?;
        }
        let e = self.preparar(&q, a.imagem.as_deref(), a.malha.as_deref())?;
        let vistas = self.preparar_vistas(&q, &a.vistas)?;
        if q.provedor == LOCAL && !q.tipo.derivado() {
            let m = self.modelo_local(&q)?;
            self.local_pronto(m).map_err(|m| Falha::nova(ex::CodigoErro::ModeloIndisponivel, m))?;
            q.modelo = m.id.into();
        } else if let Some(m) = provedores::provedor(&q.provedor).and_then(|p| p.modelo(&q.modelo)) {
            q.modelo = m.id.into();
        }
        if q.tipo == Tipo::Textura {
            q.textura = true;
        }
        let id = format!("3d-{}", chamadas::novo_id());
        let pasta = self.pasta_da_tarefa(&id);
        let disco = |e: std::io::Error| Falha::interna(format!("não deu para gravar a tarefa em {}: {e}", pasta.display()));
        std::fs::create_dir_all(&pasta).map_err(disco)?;
        let mut arquivos = Vec::new();
        for (nome, b) in [("entrada.png", &e.imagem), ("entrada.glb", &e.malha)] {
            if let Some(b) = b {
                std::fs::write(pasta.join(nome), b.as_slice()).map_err(disco)?;
                arquivos.push(nome.to_string());
            }
        }
        for (nome, b) in vistas {
            std::fs::write(pasta.join(&nome), b).map_err(disco)?;
            arquivos.push(nome);
        }
        let t = Tarefa3d {
            id: id.clone(),
            estimativa: provedores::provedor(&q.provedor).and_then(|p| provedores::custo_de_tabela(p, &q)),
            pedido: q,
            origem: origem.into(),
            etapa: "na fila".into(),
            criada_ms: agora_ms() as u64,
            arquivos,
            ..Default::default()
        };
        self.gravar(&t);
        self.tarefas.lock().unwrap().insert(id, t.clone());
        let _ = self.mudancas.send(t.clone());
        self.comecar(&t.id, e, false);
        Ok(t)
    }

    /// Volta a buscar o resultado de uma tarefa que já foi criada no provedor (não cria — nem paga — outra).
    pub fn retomar(self: &Arc<Self>, id: &str) -> Result<Tarefa3d, Falha> {
        let t = self.tarefa(id).ok_or_else(|| invalido("esta tarefa 3D não existe"))?;
        if !t.pode_retomar() {
            return Err(invalido("não há o que buscar: a tarefa não chegou a ser criada no provedor, ou já terminou"));
        }
        self.exigir(provedores::provedor(&t.pedido.provedor).ok_or_else(|| invalido("provedor desconhecido"))?)?;
        let t = self
            .mudar(id, |t| {
                t.estado = Estado::NaFila;
                t.etapa = "buscando o resultado".into();
                (t.erro, t.motivo, t.fim_ms) = (String::new(), String::new(), 0);
            })
            .ok_or_else(|| invalido("esta tarefa 3D não existe"))?;
        self.comecar(id, Entrada::default(), true);
        Ok(t)
    }

    fn comecar(self: &Arc<Self>, id: &str, e: Entrada, retomar: bool) {
        let bandeira = Arc::new(AtomicBool::new(false));
        self.cancelar.lock().unwrap().insert(id.to_string(), bandeira.clone());
        if let Some(t) = self.tarefa(id).filter(|t| t.pedido.provedor == LOCAL) {
            self.fila_local.entrar(id, t.pedido.prioridade);
        }
        let (eu, id) = (self.clone(), id.to_string());
        let feito = std::thread::Builder::new().name(format!("3d {id}")).spawn({
            let (eu, id) = (eu.clone(), id.clone());
            move || {
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| eu.rodar(&id, &e, retomar, &bandeira)));
                let r = r.unwrap_or_else(|_| Err(Falha::interna("a tarefa 3D falhou")));
                eu.terminar(&id, r);
            }
        });
        if feito.is_err() {
            eu.terminar(&id, Err(Falha::interna("não deu para começar a tarefa")));
        }
    }

    fn terminar(&self, id: &str, r: Result<(), Falha>) {
        self.cancelar.lock().unwrap().remove(id);
        self.fila_local.sair(id);
        let t = self.mudar(id, |t| {
            t.fim_ms = agora_ms() as u64;
            match r {
                Ok(()) => {
                    t.estado = Estado::Pronta;
                    t.progresso = Some(1.0);
                    t.etapa = "pronta".into();
                }
                Err(f) => {
                    let cancelada = f.codigo == ex::CodigoErro::Cancelado;
                    t.estado = if cancelada { Estado::Cancelada } else { Estado::Erro };
                    t.motivo = if cancelada { "cancelado".into() } else { f.motivo };
                    t.erro = f.mensagem;
                }
            }
        });
        if let Some(t) = t {
            self.registro.publicar(json!({ "tipo": "3d", "tarefa": t.id, "estado": t.estado.nome(), "provedor": t.pedido.provedor }));
        }
    }

    /// Pede o cancelamento. O que acontece no provedor depende dele: fica no `erro` da tarefa.
    pub fn cancelar(&self, id: &str) -> bool {
        self.cancelar.lock().unwrap().get(id).map(|b| b.store(true, Ordering::Relaxed)).is_some()
    }

    /// Apaga a tarefa terminada e os arquivos dela.
    pub fn apagar(&self, id: &str) -> Result<(), String> {
        let t = self.tarefa(id).ok_or("esta tarefa 3D não existe")?;
        if !t.estado.terminou() {
            return Err("cancele a tarefa antes de apagar".into());
        }
        let pasta = self.pasta_da_tarefa(id);
        match std::fs::remove_dir_all(&pasta) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(format!("não deu para apagar {}: {e}", pasta.display())),
            _ => {}
        }
        self.tarefas.lock().unwrap().remove(id);
        Ok(())
    }

    fn rodar(&self, id: &str, e: &Entrada, retomar: bool, bandeira: &AtomicBool) -> Result<(), Falha> {
        let t = self.tarefa(id).ok_or_else(|| invalido("tarefa sumiu"))?;
        let cancelada = || Falha::nova(ex::CodigoErro::Cancelado, "cancelada antes de começar: nada foi enviado");
        let parar = || bandeira.load(Ordering::Relaxed);
        let t0 = Instant::now();
        if t.pedido.provedor == LOCAL {
            while !self.fila_local.e_a_vez(id) || self.local_ocupado.swap(true, Ordering::SeqCst) {
                if parar() {
                    return Err(cancelada());
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            // um pânico no meio não pode deixar a vaga presa
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.rodar_local(&t, &parar)));
            self.local_ocupado.store(false, Ordering::SeqCst);
            let r = r.unwrap_or_else(|_| Err(Falha::interna("a geração 3D falhou")));
            self.medir(&t, &r, t0, None);
            return r.and_then(|()| self.guardar_modelo(id, None, None));
        }
        let p = provedores::provedor(&t.pedido.provedor).ok_or_else(|| invalido("provedor desconhecido"))?;
        while self.ativas.fetch_add(1, Ordering::SeqCst) >= MAX_SIMULTANEAS {
            self.ativas.fetch_sub(1, Ordering::SeqCst);
            if parar() {
                return Err(cancelada());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let mut rastro = Rastro {
            inicio: t0,
            c: Chamada {
                id: chamadas::novo_id(),
                pedido_id: id.into(),
                origem: t.origem.clone(),
                tipo: "3d".into(),
                provedor: p.id.into(),
                inicio_unix_ms: agora_ms() as u64,
                medidas: Medidas { modelo_pedido: format!("{}:{}", p.id, t.pedido.modelo), chamadas: 1, ..Default::default() },
                ..Default::default()
            },
            k: Conteudo::default(),
            conteudo: self.online.chamadas.guarda_conteudo(),
            pedidos: 0,
        };
        rastro.marco("começo");
        let r = self.rodar_api(&t, p, e, retomar, &parar, &mut rastro);
        self.ativas.fetch_sub(1, Ordering::SeqCst);
        self.medir(&t, &r, t0, Some(rastro));
        r
    }

    fn medir(&self, t: &Tarefa3d, r: &Result<(), Falha>, t0: Instant, rastro: Option<Rastro>) {
        let motivo = match r {
            Ok(()) => String::new(),
            Err(f) if f.codigo == ex::CodigoErro::Cancelado => "cancelado".into(),
            Err(f) if f.motivo.is_empty() => "erro".into(),
            Err(f) => f.motivo.clone(),
        };
        let erro = r.as_ref().err().map(|f| f.mensagem.clone()).unwrap_or_default();
        let resultado: String = chamadas::resultado_do_motivo(&motivo).into();
        let duracao_ms = t0.elapsed().as_secs_f64() * 1000.0;
        let online = rastro.map(|mut x| {
            x.marco("fim");
            let custo = self.tarefa(&t.id).and_then(|t| t.custo);
            let ultima = x.c.tentativas.last().cloned().unwrap_or_default();
            let m = &mut x.c.medidas;
            m.total_ms = duracao_ms;
            m.custo_usd = custo.as_ref().and_then(|c| c.usd);
            m.custo_origem = if m.custo_usd.is_some() { "informado".into() } else { String::new() };
            m.status_http = ultima.status;
            m.limites = chamadas::limites(&ultima.cabecalhos);
            m.id_no_provedor = self.tarefa(&t.id).and_then(|t| t.referencia).and_then(|r| r["id"].as_str().map(String::from));
            m.repeticoes = x.c.tentativas.iter().filter(|t| t.espera_ms.is_some()).count() as u32;
            (x.c.resultado, x.c.motivo, x.c.erro) = (resultado.clone(), motivo.clone(), erro.clone());
            self.online.chamadas.guardar(x.c, x.conteudo.then_some(x.k)).medidas
        });
        self.desempenho.guardar(Medida {
            inicio_unix_ms: t.criada_ms,
            pedido_id: t.id.clone(),
            origem: t.origem.clone(),
            modelo: if t.pedido.tipo == Tipo::Otimizar {
                "otimizar malha (3D)".into()
            } else if t.pedido.tipo == Tipo::Cabelo {
                "cabelo em tiras (3D)".into()
            } else if t.pedido.provedor == LOCAL { format!("{} (3D)", modelos::achar(&t.pedido.modelo).map_or("local", |m| m.nome)) } else { format!("{}:{}", t.pedido.provedor, t.pedido.modelo) },
            dispositivo: if online.is_some() { "online".into() } else if t.pedido.tipo.derivado() { "cpu".into() } else if modelos::e_triposr(&t.pedido.modelo) { self.config_local().dispositivo } else { "cuda".into() },
            provedor: if online.is_some() { t.pedido.provedor.clone() } else { String::new() },
            resultado,
            motivo,
            erro,
            fim: if r.is_ok() { "fim".into() } else { String::new() },
            duracao_ms,
            online,
            ..Default::default()
        });
    }

    fn rodar_api(&self, t: &Tarefa3d, p: &'static Provedor3d, e: &Entrada, retomar: bool, parar: &dyn Fn() -> bool, x: &mut Rastro) -> Result<(), Falha> {
        let id = t.id.as_str();
        let base = self.online.url_de(p.id, p.url_padrao);
        let referencia = match (&t.referencia, retomar) {
            (Some(r), true) => r.clone(),
            _ => {
                self.mudar(id, |t| {
                    t.estado = Estado::Enviando;
                    t.etapa = format!("enviando para {}", p.nome);
                });
                let mut tokens = Vec::new();
                for c in provedores::envios(p, &base, e) {
                    let v = self.passo(&c, p, parar, x)?;
                    tokens.push(provedores::token_do_envio(&v).ok_or_else(|| falha_do(p, "não aceitou o arquivo enviado"))?);
                }
                x.marco("arquivos enviados");
                let c = provedores::criar(p, &base, &t.pedido, e, &tokens);
                x.c.metodo = c.metodo.into();
                x.c.url = segredos::url(&c.url);
                if x.conteudo
                    && let Corpo::Json(j) = &c.corpo
                {
                    x.k.pedido = chamadas::separar_imagens(j, &mut x.k.imagens);
                }
                let v = self.passo(&c, p, parar, x)?;
                provedores::referencia(p, &v).ok_or_else(|| falha_do(p, "não devolveu o número da tarefa"))?
            }
        };
        // daqui em diante a tarefa existe (e pode ser cobrada): a referência fica gravada antes de qualquer outra coisa
        self.mudar(id, |t| {
            t.referencia = Some(referencia.clone());
            t.estado = Estado::Gerando;
            t.etapa = "gerando".into();
        });
        x.marco("tarefa criada no provedor");
        let ate = Instant::now() + PRAZO;
        let saida = loop {
            if parar() || !self.online.aceito() {
                return Err(self.cancelar_no_provedor(p, &base, &referencia, x));
            }
            let v = match self.passo(&provedores::consultar(p, &base, &referencia), p, parar, x) {
                // cancelada no meio da consulta: a tarefa existe lá, então o cancelamento vai para o provedor
                Err(f) if f.codigo == ex::CodigoErro::Cancelado => return Err(self.cancelar_no_provedor(p, &base, &referencia, x)),
                r => r?,
            };
            let c = provedores::ler_consulta(p, &v);
            self.mudar(id, |t| {
                t.progresso = c.progresso.or(t.progresso);
                t.etapa = if c.na_fila { "na fila do provedor".into() } else { "gerando".into() };
                t.custo = c.custo.clone().or(t.custo.take());
            });
            match c.fim {
                Some(Ok(s)) => {
                    break match provedores::resultado_a_parte(p, &referencia) {
                        Some(c) => provedores::ler_resultado_a_parte(&self.passo(&c, p, parar, x)?).map_err(|m| falha_do(p, &m))?,
                        None => s,
                    };
                }
                Some(Err(m)) => return Err(falha_do(p, &segredos::mascarar(&m))),
                None if Instant::now() > ate => {
                    return Err(Falha::nova(
                        ex::CodigoErro::ProvedorOnline,
                        format!("{}: passou de {} min sem terminar; a tarefa segue lá — tente buscar o resultado mais tarde", p.nome, PRAZO.as_secs() / 60),
                    )
                    .com_motivo("tempo_esgotado"));
                }
                None => {}
            }
            let intervalo = *self.intervalo.lock().unwrap();
            let volta = Instant::now() + intervalo;
            while Instant::now() < volta && !parar() && self.online.aceito() {
                std::thread::sleep(Duration::from_millis(50).min(intervalo));
            }
        };
        x.marco("modelo pronto no provedor");
        self.mudar(id, |t| {
            t.estado = Estado::Baixando;
            t.progresso = None;
            t.etapa = "baixando o modelo".into();
        });
        let glb = self.baixar(p, &base, &saida.glb, parar, x)?;
        // sem prévia o modelo continua valendo
        let previa = saida.previa.and_then(|u| self.baixar(p, &base, &u, parar, x).ok());
        self.guardar_modelo(id, Some(glb), previa)
    }

    /// Um pedido ao provedor, com o aceite e a chave conferidos agora, anotado na depuração.
    fn passo(&self, c: &Chamada3d, p: &Provedor3d, parar: &dyn Fn() -> bool, x: &mut Rastro) -> Result<Value, Falha> {
        let chave = self.exigir(p)?;
        let cab = provedores::cabecalhos(p, &chave);
        if x.c.cabecalhos_pedido.is_empty() {
            x.c.cabecalhos_pedido = segredos::cabecalhos(&cab);
        }
        let fora = || parar() || !self.online.aceito();
        let r = {
            let (tentativas, k, conteudo) = (&mut x.c.tentativas, &mut x.k, x.conteudo);
            enviar(c, &cab, &chave, x.inicio, &fora, &mut |mut t| {
                let corpo = std::mem::take(&mut t.corpo_erro);
                if conteudo && !corpo.is_empty() {
                    k.erros.push(corpo);
                }
                // as consultas repetidas não enchem a depuração: ficam as primeiras, as com erro e a última
                if t.motivo.is_empty() && tentativas.len() >= MAX_RESPOSTAS {
                    tentativas.pop();
                }
                tentativas.push(t);
            })
        };
        x.pedidos += 1;
        let r = match r {
            Ok(r) => r,
            Err(e) if e.motivo == "cancelado" => {
                return Err(self
                    .online
                    .exigir_consentimento()
                    .err()
                    .unwrap_or_else(|| Falha::nova(ex::CodigoErro::Cancelado, "cancelada durante o envio; se o provedor já tinha recebido, ele pode cobrar")));
            }
            Err(e) => return Err(e.falha(p.nome)),
        };
        let v: Value = serde_json::from_slice(&r.corpo).map_err(|_| falha_do(p, "respondeu algo que não é JSON"))?;
        if x.conteudo {
            let ev = EventoFluxo {
                ms: x.inicio.elapsed().as_secs_f64() * 1000.0,
                evento: format!("{} {}", c.metodo, segredos::url(&c.url)),
                dado: sem_assinaturas(&v).to_string(),
            };
            if x.k.eventos.len() >= MAX_RESPOSTAS {
                x.k.eventos.pop();
                x.k.eventos_cortados += 1;
            }
            x.k.eventos.push(ev);
        }
        // a Tripo responde 200 com `code` diferente de zero em alguns erros
        if p.id == "tripo" && v["code"].as_i64().is_some_and(|c| c != 0) {
            return Err(falha_do(p, &segredos::mascarar(v["message"].as_str().unwrap_or("recusou o pedido"))));
        }
        Ok(v)
    }

    /// Tenta cancelar lá e diz, em português, o que de fato aconteceu com a cobrança.
    fn cancelar_no_provedor(&self, p: &Provedor3d, base: &str, r: &Value, x: &mut Rastro) -> Falha {
        x.marco("cancelamento pedido");
        if let Err(f) = self.online.exigir_consentimento() {
            return f; // revogou: nem o cancelamento sai mais daqui
        }
        let cancelada = |m: String| Falha::nova(ex::CodigoErro::Cancelado, m);
        let Some(c) = provedores::cancelar(p, base, r) else {
            return cancelada(format!("cancelada aqui, mas a {} não tem como cancelar: a tarefa termina lá e é cobrada", p.nome));
        };
        match self.passo_solto(&c, p) {
            Ok(()) => cancelada(format!("cancelada também na {}", p.nome)),
            Err(e) => cancelada(format!("cancelada aqui, mas a {} não cancelou ({}): a tarefa pode terminar lá e ser cobrada", p.nome, e.mensagem)),
        }
    }

    fn passo_solto(&self, c: &Chamada3d, p: &Provedor3d) -> Result<(), ErroOnline> {
        let chave = self.exigir(p).map_err(|f| ErroOnline::novo(0, "provedor", f.mensagem))?;
        enviar(c, &provedores::cabecalhos(p, &chave), &chave, Instant::now(), &|| false, &mut |_| {}).map(|_| ())
    }

    /// Baixa um arquivo do endereço que o provedor deu. Vai SEM a chave (o endereço já é assinado) e só por https — ou
    /// na própria máquina, quando a URL base também é (proxy local, testes).
    fn baixar(&self, p: &Provedor3d, base: &str, url: &str, parar: &dyn Fn() -> bool, x: &mut Rastro) -> Result<Vec<u8>, Falha> {
        self.online.exigir_consentimento()?;
        let local = |u: &str| u.starts_with("http://127.0.0.1") || u.starts_with("http://localhost");
        if !(url.starts_with("https://") || local(url) && local(base)) {
            return Err(falha_do(p, "mandou um endereço de download que não é https"));
        }
        let c = CorpoHttp::nenhum();
        let r = http::pedir("GET", url, &[], &c, "", x.inicio, MAX_BAIXAR, &|| parar() || !self.online.aceito(), &mut |t| x.c.tentativas.push(t));
        r.map(|r| r.corpo).map_err(|e| {
            if e.motivo == "cancelado" {
                Falha::nova(ex::CodigoErro::Cancelado, "cancelada durante o download; o modelo já tinha sido gerado")
            } else {
                e.falha(p.nome)
            }
        })
    }

    /// Confere o `.glb`, tira as texturas e grava tudo. `None` = o executor local já pôs os arquivos na pasta.
    fn guardar_modelo(&self, id: &str, glb: Option<Vec<u8>>, previa: Option<Vec<u8>>) -> Result<(), Falha> {
        let pasta = self.pasta_da_tarefa(id);
        let disco = |e: std::io::Error| Falha::interna(format!("não deu para gravar em {}: {e}", pasta.display()));
        let caminho = pasta.join("modelo.glb");
        let bytes = match glb {
            Some(b) => b,
            None => std::fs::read(&caminho).map_err(|_| Falha::interna("o executor local não deixou o modelo.glb"))?,
        };
        let resumo = glb::conferir(&bytes).map_err(|m| Falha::nova(ex::CodigoErro::ProvedorOnline, format!("o modelo recebido não serve: {m}")).com_motivo("provedor"))?;
        std::fs::write(&caminho, &bytes).map_err(disco)?;
        let mut novos = vec!["modelo.glb".to_string()];
        if let Some(p) = previa.and_then(|p| preparar_imagem(&p).ok()) {
            std::fs::write(pasta.join("previa.png"), p).map_err(disco)?;
        }
        if pasta.join("previa.png").exists() {
            novos.push("previa.png".into());
        }
        if pasta.join(cabelo::FBX).exists() {
            novos.push(cabelo::FBX.into());
        }
        for t in glb::texturas(&bytes) {
            let nome = format!("textura-{}.{}", t.nome, t.extensao);
            std::fs::write(pasta.join(&nome), &t.bytes).map_err(disco)?;
            novos.push(nome);
        }
        self.mudar(id, |t| {
            t.arquivos.retain(|a| a.starts_with("entrada"));
            t.arquivos.extend(novos);
            t.resumo = Some(resumo);
            t.bytes = bytes.len() as u64;
        });
        Ok(())
    }
}

fn falha_do(p: &Provedor3d, m: &str) -> Falha {
    Falha::nova(ex::CodigoErro::ProvedorOnline, format!("{}: {m}", p.nome)).com_motivo("provedor")
}

/// Monta o corpo e manda.
fn enviar(
    c: &Chamada3d,
    cab: &[(String, String)],
    chave: &str,
    inicio: Instant,
    cancelado: &dyn Fn() -> bool,
    ao_tentar: &mut dyn FnMut(http::Tentativa),
) -> Result<http::RespostaHttp, ErroOnline> {
    let corpo = match &c.corpo {
        Corpo::Nada => CorpoHttp::nenhum(),
        Corpo::Json(v) => CorpoHttp { bytes: Arc::new(v.to_string().into_bytes()), tipo: "application/json".into() },
        Corpo::Arquivo { nome, tipo, bytes } => {
            let limite = format!("----motor-llm-{}", chamadas::novo_id());
            let mut b = format!("--{limite}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{nome}\"\r\nContent-Type: {tipo}\r\n\r\n").into_bytes();
            b.extend_from_slice(bytes);
            b.extend_from_slice(format!("\r\n--{limite}--\r\n").as_bytes());
            CorpoHttp { bytes: Arc::new(b), tipo: format!("multipart/form-data; boundary={limite}") }
        }
    };
    http::pedir(c.metodo, &c.url, cab, &corpo, chave, inicio, 32 << 20, cancelado, ao_tentar)
}
