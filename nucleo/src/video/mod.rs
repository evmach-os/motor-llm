//! Vídeo neste computador: de um texto, de uma imagem (com ou sem a última), continuar um vídeo, mudá-lo pelo texto, trocar a
//! pessoa dele pela de uma imagem e aumentar os quadros por segundo. Nada sai daqui ao gerar: a rede só é usada para baixar os modelos, quando a pessoa pede. Os
//! modelos, as licenças e os limites estão em `docs/VIDEO.md`.
//!
//! Uma tarefa por vez, como nas imagens; as outras esperam na fila. Cada uma fica em `dados\video\tarefas\<id>\` com o pedido,
//! as imagens de entrada, o vídeo e a capa.
//!
//! ```text
//! mod.rs ── pedido, recusas, fila, histórico   modelos.rs ── o catálogo, baixar e remover
//! gerar.rs ── o trabalho de uma tarefa         mascara.rs ── quem é trocado (só contas)
//! processo.rs ── o programa filho              arquivos.rs ── endereços, tamanhos e SHA-256
//! editar.dgl, trocar_pessoa.dgl ── os roteiros do sd-cli
//! ```

mod arquivos;
mod gerar;
mod mascara;
pub mod modelos;
mod processo;
mod residente;
#[cfg(test)]
mod testes;

use crate::desempenho::{Desempenho, Medida};
use crate::fila::Fila;
use crate::conteudo;
use crate::imagens::{Estado, Imagens, id_valido, preparar_entrada};
use crate::midia;
use crate::online::chamadas;
use crate::registro::{Registro, agora_ms};
use crate::saida::Falha;
use modelos::ModeloVideo;
use protocolo::externo as ex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::broadcast;

const MAX_TEXTO: usize = 8_000;
/// O maior vídeo que vem dentro do pedido; do computador, por caminho, vale o limite de `midia`.
pub const MAX_VIDEO: usize = 60 << 20;
/// O maior trecho de um vídeo de entrada, em segundos, ao mudar ou trocar a pessoa.
pub const MAX_ENTRADA_S: u32 = 60;
/// Quanto dá para acrescentar de uma vez a um vídeo, em segundos.
pub const MAX_MAIS_S: u32 = 60;
const MINIMO_DE_QUADROS: u32 = 5;
const LADO: std::ops::RangeInclusive<u32> = 256..=1280;
const FPS: std::ops::RangeInclusive<u32> = 8..=30;
/// Quanto a edição se afasta do original quando o pedido não diz.
pub const FORCA_PADRAO: f32 = 0.85;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Modo {
    #[default]
    Texto,
    /// parte da primeira imagem; com a segunda, ela é o último quadro
    Imagem,
    /// muda o vídeo inteiro pelo texto; `forca` diz quanto
    Editar,
    /// a pessoa do vídeo vira a da imagem; o resto do vídeo fica
    TrocarPessoa,
    /// o vídeo de entrada, e mais `mais_s` segundos a partir do último quadro dele
    Continuar,
    /// o mesmo vídeo com `fps` quadros por segundo; não usa texto
    AumentarQuadros,
}

impl Modo {
    pub fn nome(self) -> &'static str {
        match self {
            Modo::Texto => "texto",
            Modo::Imagem => "imagem",
            Modo::Editar => "editar",
            Modo::TrocarPessoa => "trocar_pessoa",
            Modo::Continuar => "continuar",
            Modo::AumentarQuadros => "aumentar_quadros",
        }
    }
    /// Vazio = texto.
    pub fn ler(nome: &str) -> Option<Self> {
        if nome.is_empty() {
            return Some(Modo::Texto);
        }
        [Modo::Texto, Modo::Imagem, Modo::Editar, Modo::TrocarPessoa, Modo::Continuar, Modo::AumentarQuadros].into_iter().find(|m| m.nome() == nome)
    }
    fn de_video(self) -> bool {
        matches!(self, Modo::Editar | Modo::TrocarPessoa | Modo::Continuar | Modo::AumentarQuadros)
    }
    /// O maior trecho do vídeo de entrada, em segundos.
    fn maximo_s(self) -> u32 {
        match self {
            Modo::Continuar => 120,
            // vai aos poucos para o disco e para o arquivo
            Modo::AumentarQuadros => 600,
            _ => MAX_ENTRADA_S,
        }
    }
}

/// De 0 a 1, da esquerda para a direita e de cima para baixo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Ponto {
    pub x: f32,
    pub y: f32,
}

/// Zero ou vazio = o padrão do modelo.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct PedidoVideo {
    pub modelo: String,
    pub modo: Modo,
    pub positivo: String,
    pub negativo: String,
    /// um arquivo deste computador; vazio = o vídeo veio dentro do pedido
    pub video_caminho: String,
    pub inicio_s: f32,
    /// do trecho do vídeo de entrada (0 = até o fim) ou do vídeo a gerar (0 = o padrão)
    pub duracao_s: f32,
    /// só em `continuar`: quantos segundos acrescentar (0 = o padrão do modelo)
    pub mais_s: f32,
    pub largura: u32,
    pub altura: u32,
    pub fps: u32,
    pub passos: u32,
    pub guia: f32,
    /// 0 a 1, só em `editar`
    pub forca: f32,
    /// ausente = sorteada (e gravada aqui)
    pub semente: Option<u32>,
    /// quem trocar, no começo do trecho; ausente = a maior
    pub pessoa: Option<Ponto>,
    pub manter_som: bool,
    /// A PESSOA declarou que quem aparece é personagem inventado ou autorizou. Vale só para este pedido.
    pub autorizado: bool,
    /// maior sai antes na fila
    pub prioridade: i32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct TarefaVideo {
    pub id: String,
    pub pedido: PedidoVideo,
    /// quantos quadros tem (ou terá) o resultado
    pub quadros: u32,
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
    /// a placa em que rodou
    pub placa: String,
    /// na pasta da tarefa: entrada-N.png
    pub entradas: Vec<String>,
    /// na pasta da tarefa: a cópia do vídeo que veio no pedido; sai quando a tarefa termina
    pub video: String,
    /// na pasta da tarefa: video.mp4 e capa.jpg
    pub arquivos: Vec<String>,
}

pub struct Video {
    pasta: PathBuf,
    /// a pasta dos modelos, o programa que gera e o que tira o fundo
    imagens: Arc<Imagens>,
    registro: Arc<Registro>,
    desempenho: Arc<Desempenho>,
    tarefas: Mutex<BTreeMap<String, TarefaVideo>>,
    cancelar: Mutex<HashMap<String, Arc<AtomicBool>>>,
    fila: Fila,
    mudancas: broadcast::Sender<TarefaVideo>,
    ocupado: AtomicBool,
    baixando: Mutex<HashMap<&'static str, modelos::Baixando>>,
    escolhas: crate::nivel::Escolhas,
}

fn invalido(m: impl Into<String>) -> Falha {
    Falha::nova(ex::CodigoErro::PedidoInvalido, m)
}

/// Um tamanho perto da área do modelo, com a proporção de `l`×`a`.
fn no_tamanho(m: &ModeloVideo, l: u32, a: u32) -> (u32, u32) {
    let proporcao = (l as f32 / a.max(1) as f32).clamp(0.4, 2.5);
    let area = (m.largura * m.altura) as f32;
    let lado = |v: f32| ((v / m.multiplo as f32).round() as u32 * m.multiplo).clamp(256, *LADO.end());
    let altura = (area / proporcao).sqrt();
    let (mut l, mut a) = (lado(altura * proporcao), lado(altura));
    while l * a > m.area_max {
        if l >= a { l -= m.multiplo } else { a -= m.multiplo }
    }
    (l, a)
}

/// Os quadros por segundo de um arquivo, como número inteiro: 29,97 conta como 30.
fn cadencia_inteira(fps: f64) -> u32 {
    (fps.round() as u32).clamp(1, midia::MAX_FPS)
}

/// Quantos quadros novos a continuação tem (0 nos outros modos).
fn quadros_a_mais(q: &PedidoVideo) -> u32 {
    if q.modo == Modo::Continuar { ((q.mais_s * q.fps as f32).round() as u32).max(1) } else { 0 }
}

/// O trecho pedido dentro de um vídeo de `total` segundos.
fn acertar_trecho(q: &mut PedidoVideo, total: f32) -> Result<(), Falha> {
    let max = q.modo.maximo_s();
    if q.inicio_s >= total {
        return Err(invalido(format!("o trecho começa em {:.1} s, mas o vídeo tem {total:.1} s", q.inicio_s)));
    }
    let resta = total - q.inicio_s;
    q.duracao_s = if q.duracao_s == 0.0 { resta } else { q.duracao_s.min(resta) };
    if q.duracao_s > max as f32 + 0.05 {
        return Err(invalido(format!("o trecho tem {:.0} s: escolha um de até {max} s", q.duracao_s)));
    }
    q.duracao_s = q.duracao_s.min(max as f32);
    Ok(())
}

/// O que não depende do modelo nem do vídeo: vem antes de gravar qualquer coisa.
fn conferir(q: &PedidoVideo, imagens: usize, tem_video: bool) -> Result<(), Falha> {
    // antes de tudo: nem a fila vê um pedido assim
    conteudo::conferir(&q.positivo, &q.negativo, if q.modo.de_video() || q.modo == Modo::Imagem || imagens > 0 { conteudo::Uso::Mudar } else { conteudo::Uso::Criar })?;
    if q.modo == Modo::TrocarPessoa && !q.autorizado {
        return Err(invalido("para trocar a pessoa, alguém precisa declarar que quem aparece no vídeo e na imagem é personagem inventado ou autorizou; um agente de IA não pode declarar isso").com_motivo("sem_autorizacao"));
    }
    if q.positivo.trim().is_empty() && !matches!(q.modo, Modo::TrocarPessoa | Modo::AumentarQuadros) {
        return Err(invalido("descreva o vídeo que você quer"));
    }
    if q.positivo.len() > MAX_TEXTO || q.negativo.len() > MAX_TEXTO {
        return Err(invalido(format!("o texto pode ter até {MAX_TEXTO} caracteres")));
    }
    if !q.inicio_s.is_finite() || !q.duracao_s.is_finite() || !q.mais_s.is_finite() || !q.guia.is_finite() || !q.forca.is_finite() || q.inicio_s < 0.0 || q.duracao_s < 0.0 || q.mais_s < 0.0 {
        return Err(invalido("há um número inválido no pedido"));
    }
    match (q.modo, imagens) {
        (Modo::Texto, 1..) => return Err(invalido("há imagem de entrada, mas o pedido é só de texto")),
        (Modo::Imagem, 0 | 3..) => return Err(invalido("mande a imagem do começo e, se quiser, a do fim")),
        (Modo::Editar, 1..) => return Err(invalido("editar usa só o vídeo e o texto, sem imagem")),
        (Modo::Continuar | Modo::AumentarQuadros, 1..) => return Err(invalido("este modo usa só o vídeo, sem imagem")),
        (Modo::TrocarPessoa, 0 | 2..) => return Err(invalido("mande uma imagem de quem vai entrar no vídeo")),
        _ => {}
    }
    if q.modo.de_video() != tem_video {
        return Err(invalido(if tem_video { "este modo não usa vídeo de entrada" } else { "mande o vídeo de entrada" }));
    }
    if q.pessoa.is_some_and(|p| !(0.0..=1.0).contains(&p.x) || !(0.0..=1.0).contains(&p.y)) {
        return Err(invalido("o ponto da pessoa vai de 0 a 1 nos dois eixos"));
    }
    Ok(())
}

impl Video {
    pub fn abrir(dados: &Path, imagens: Arc<Imagens>, registro: Arc<Registro>, desempenho: Arc<Desempenho>) -> Arc<Self> {
        let pasta = dados.join("video");
        let mut tarefas = BTreeMap::new();
        for e in std::fs::read_dir(pasta.join("tarefas")).into_iter().flatten().flatten() {
            let Some(mut t) = std::fs::read(e.path().join("tarefa.json")).ok().and_then(|b| serde_json::from_slice::<TarefaVideo>(&b).ok()) else { continue };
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
                t.erro = "o motor fechou antes de o vídeo ficar pronto".into();
            }
            // quadros e cópia do vídeo de uma tarefa que o fechamento interrompeu
            let _ = std::fs::remove_dir_all(e.path().join("obra"));
            tarefas.insert(t.id.clone(), t);
        }
        Arc::new(Self {
            pasta,
            imagens,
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

    /// Quem acha a pessoa no vídeo está baixado?
    pub fn recorte_pronto(&self) -> bool {
        self.imagens.tresd.as_ref().is_some_and(|t| t.recorte_pronto())
    }

    /// Um vídeo está sendo gerado agora?
    pub fn gerando(&self) -> bool {
        self.ocupado.load(Ordering::SeqCst)
    }

    /// O modelo do padrão que gera agora: o principal, ou a reserva quando ele não está baixado (ou, por nível, quando nada
    /// dele cabe). `modo` ausente = qualquer um serve.
    pub fn em_uso(&self, modo: Option<Modo>, p: &crate::config::Padrao) -> Option<String> {
        [&p.modelo, &p.reserva]
            .into_iter()
            .filter(|m| !m.is_empty())
            .filter_map(|m| self.escolhas.resolver(m, || self.candidatos(modo)))
            .find(|m| modelos::achar(m).is_some_and(|m| modo.map_or(!m.aumenta(), |x| m.faz(x)) && self.modelo_baixado(m)))
    }

    pub fn assinar(&self) -> broadcast::Receiver<TarefaVideo> {
        self.mudancas.subscribe()
    }

    /// Da mais nova para a mais antiga.
    pub fn tarefas(&self) -> Vec<TarefaVideo> {
        let mut v: Vec<_> = self.tarefas.lock().unwrap().values().filter(|t| t.origem != crate::testar::ORIGEM).cloned().collect();
        v.sort_by(|a, b| b.criada_ms.cmp(&a.criada_ms).then(b.id.cmp(&a.id)));
        v
    }

    pub fn tarefa(&self, id: &str) -> Option<TarefaVideo> {
        self.tarefas.lock().unwrap().get(id).cloned()
    }

    pub fn pasta_da_tarefa(&self, id: &str) -> PathBuf {
        self.pasta.join("tarefas").join(id)
    }

    /// Um arquivo da tarefa (só os que ela declara).
    pub fn arquivo(&self, id: &str, nome: &str) -> Option<PathBuf> {
        let t = self.tarefa(id)?;
        t.arquivos.iter().chain(&t.entradas).any(|a| a == nome).then(|| self.pasta_da_tarefa(id).join(nome)).filter(|p| p.exists())
    }

    fn mudar(&self, id: &str, f: impl FnOnce(&mut TarefaVideo)) -> Option<TarefaVideo> {
        // grava e avisa ainda com a trava: fora dela, duas mudanças juntas podiam deixar em disco a mais velha
        let mut g = self.tarefas.lock().unwrap();
        let t = g.get_mut(id)?;
        f(t);
        let t = t.clone();
        self.gravar(&t);
        let _ = self.mudancas.send(t.clone());
        Some(t)
    }

    fn gravar(&self, t: &TarefaVideo) {
        let pasta = self.pasta_da_tarefa(&t.id);
        let tmp = pasta.join("tarefa.json.tmp");
        if std::fs::write(&tmp, serde_json::to_vec_pretty(t).unwrap_or_default()).is_ok() {
            let _ = std::fs::rename(&tmp, pasta.join("tarefa.json"));
        }
    }

    fn escolher_modelo(&self, q: &PedidoVideo) -> Result<&'static ModeloVideo, Falha> {
        if q.modelo.is_empty() {
            let serve = || modelos::MODELOS.iter().filter(|m| m.faz(q.modo));
            return serve().find(|m| self.modelo_baixado(m)).or_else(|| serve().next()).ok_or_else(|| invalido("nenhum modelo faz isso"));
        }
        let m = modelos::achar(&q.modelo).ok_or_else(|| invalido(format!("modelo de vídeo desconhecido: \"{}\"", q.modelo)))?;
        if !m.faz(q.modo) {
            let quem: Vec<&str> = modelos::MODELOS.iter().filter(|x| x.faz(q.modo)).map(|x| x.nome).collect();
            return Err(invalido(format!("o {} não faz isso; use {}", m.nome, quem.join(" ou "))));
        }
        Ok(m)
    }

    /// O mesmo vídeo, no tamanho dele, com mais quadros por segundo.
    fn completar_quadros(q: PedidoVideo, m: &ModeloVideo, (l, a, total): (u32, u32, f64), cadencia: f64) -> Result<(PedidoVideo, u32), Falha> {
        let tem = cadencia_inteira(cadencia);
        let fps = match q.fps {
            0 if tem < m.fps => m.fps,
            0 => midia::MAX_FPS,
            n => n,
        };
        if fps <= tem || fps > midia::MAX_FPS {
            return Err(invalido(format!("o vídeo já tem {tem} quadros por segundo: escolha mais que isso, até {}", midia::MAX_FPS)));
        }
        let (largura, altura) = (l & !1, a & !1);
        if largura.min(altura) < 64 {
            return Err(invalido("o vídeo é pequeno demais: cada lado precisa ter pelo menos 64 pontos"));
        }
        let mut q = PedidoVideo { modelo: m.id.into(), modo: q.modo, video_caminho: q.video_caminho, inicio_s: q.inicio_s, duracao_s: q.duracao_s, largura, altura, fps, manter_som: q.manter_som, prioridade: q.prioridade, semente: Some(0), ..Default::default() };
        acertar_trecho(&mut q, total as f32)?;
        let quadros = (q.duracao_s * fps as f32).ceil() as u32;
        Ok((q, quadros))
    }

    /// Troca o que veio vazio pelo padrão do modelo. `entrada`: (largura, altura, duração) do vídeo, ou o tamanho da imagem.
    /// `cadencia`: os quadros por segundo do vídeo de entrada. Devolve também quantos quadros o resultado tem.
    fn completar(&self, mut q: PedidoVideo, m: &ModeloVideo, entrada: Option<(u32, u32, f64)>, cadencia: f64) -> Result<(PedidoVideo, u32), Falha> {
        if q.modo == Modo::AumentarQuadros {
            return Self::completar_quadros(q, m, entrada.unwrap_or_default(), cadencia);
        }
        q.modelo = m.id.into();
        if !m.negativo && !q.negativo.trim().is_empty() {
            return Err(invalido(format!("o {} não usa prompt negativo: diga no positivo o que você quer ver", m.nome)));
        }
        // sem dizer nada, a proporção é a do que entrou; com um lado só, o outro a acompanha
        (q.largura, q.altura) = match (q.largura, q.altura, entrada) {
            // continuar no mesmo tamanho, se o modelo aceita: nada é redimensionado
            (0, 0, Some((l, a, _))) if q.modo == Modo::Continuar && l % m.multiplo == 0 && a % m.multiplo == 0 && l * a <= m.area_max && LADO.contains(&l) && LADO.contains(&a) => (l, a),
            (0, 0, Some((l, a, _))) => no_tamanho(m, l, a),
            (0, 0, None) => (m.largura, m.altura),
            (0, a, e) => (e.map_or(m.largura, |(l0, a0, _)| (f64::from(a) * f64::from(l0) / f64::from(a0.max(1))) as u32), a),
            (l, 0, e) => (l, e.map_or(m.altura, |(l0, a0, _)| (f64::from(l) * f64::from(a0) / f64::from(l0.max(1))) as u32)),
            (l, a, _) => (l, a),
        };
        for lado in [&mut q.largura, &mut q.altura] {
            if !LADO.contains(lado) {
                return Err(invalido(format!("largura e altura vão de {} a {}", LADO.start(), LADO.end())));
            }
            *lado = (*lado / m.multiplo * m.multiplo).max(256);
        }
        if q.largura * q.altura > m.area_max {
            return Err(invalido(format!("{}×{} é grande demais para o {}: diminua a largura ou a altura", q.largura, q.altura, m.nome)));
        }
        q.fps = match q.fps {
            // a continuação anda no ritmo do que já existe
            0 if q.modo == Modo::Continuar && FPS.contains(&cadencia_inteira(cadencia)) => cadencia_inteira(cadencia),
            0 => m.fps,
            n => n,
        };
        if !FPS.contains(&q.fps) {
            return Err(invalido(format!("quadros por segundo: de {} a {}", FPS.start(), FPS.end())));
        }
        if q.passos == 0 || m.passos_fixos {
            q.passos = m.passos;
        }
        if q.passos > 100 {
            return Err(invalido("passos: de 1 a 100"));
        }
        // sem negativo, o modelo é destilado: outra guia só estraga o vídeo
        if q.guia == 0.0 || !m.negativo {
            q.guia = m.guia;
        }
        if !(1.0..=20.0).contains(&q.guia) {
            return Err(invalido("guia: de 1 a 20"));
        }
        q.forca = match q.modo {
            Modo::Editar if q.forca == 0.0 => FORCA_PADRAO,
            Modo::Editar => q.forca,
            _ => 0.0,
        };
        if q.modo == Modo::Editar && !(0.05..=1.0).contains(&q.forca) {
            return Err(invalido("força: de 0,05 a 1"));
        }
        if q.modo != Modo::TrocarPessoa {
            (q.pessoa, q.autorizado) = (None, false);
        }
        if q.modo.de_video() {
            acertar_trecho(&mut q, entrada.map_or(0.0, |e| e.2) as f32)?;
            if q.modo != Modo::Continuar {
                q.mais_s = 0.0;
            } else if q.mais_s == 0.0 {
                q.mais_s = (m.quadros - 1) as f32 / q.fps as f32;
            }
            if q.mais_s > MAX_MAIS_S as f32 {
                return Err(invalido(format!("dá para acrescentar até {MAX_MAIS_S} s por vez")));
            }
            let quadros = (q.duracao_s * q.fps as f32).ceil() as u32 + quadros_a_mais(&q);
            return Ok((q, quadros));
        }
        q.mais_s = 0.0;
        q.manter_som = false;
        (q.inicio_s, q.video_caminho) = (0.0, String::new());
        let pedidos = if q.duracao_s == 0.0 { m.quadros } else { (q.duracao_s * q.fps as f32).round().max(1.0) as u32 };
        // a folga é para "5 s" num modelo de 121 quadros a 24 por segundo
        if pedidos > m.quadros_max + m.passo_quadros {
            return Err(invalido(format!("o {} faz até {:.1} s de vídeo a {} quadros por segundo", m.nome, m.quadros_max as f32 / q.fps as f32, q.fps)));
        }
        let quadros = m.quadros_validos(pedidos);
        q.duracao_s = quadros as f32 / q.fps as f32;
        Ok((q, quadros))
    }

    /// Cria a tarefa e volta na hora; o andamento chega por `assinar` (ou por `tarefa`). `video`: o que veio dentro do pedido.
    pub fn criar(self: &Arc<Self>, q: PedidoVideo, imagens: &[Vec<u8>], video: &[u8], origem: &str) -> Result<TarefaVideo, Falha> {
        if video.len() > MAX_VIDEO {
            return Err(invalido("o vídeo do pedido tem mais de 60 MB: salve no computador e mande o caminho do arquivo"));
        }
        if !video.is_empty() && !q.video_caminho.is_empty() {
            return Err(invalido("mande o vídeo ou o caminho dele, não os dois"));
        }
        conferir(&q, imagens.len(), !video.is_empty() || !q.video_caminho.is_empty())?;
        let m = self.escolher_modelo(&q)?;
        if !self.comando_de_teste() {
            let falta = |m: String| Err(Falha::nova(ex::CodigoErro::ModeloIndisponivel, m).com_motivo("modelo_ausente"));
            if !self.modelo_baixado(m) {
                return falta(format!("o {} não está baixado: baixe na tela Modelos, aba Vídeo", m.nome));
            }
            if q.modo == Modo::TrocarPessoa && !self.recorte_pronto() {
                return falta("o recorte de fundo (BiRefNet), que acha a pessoa no vídeo, não está baixado: baixe na tela Modelos, aba Vídeo".into());
            }
        }
        let midia_ruim = |m: String| Falha::nova(ex::CodigoErro::MidiaInvalida, m);
        let novo = chamadas::novo_id();
        let id = format!("vid-{novo}");
        let pasta = self.pasta_da_tarefa(&id);
        let r = (|| {
            let disco = |e: std::io::Error| Falha::interna(format!("não deu para gravar a tarefa em {}: {e}", pasta.display()));
            std::fs::create_dir_all(&pasta).map_err(disco)?;
            let (mut copia, mut entrada, mut cadencia) = (String::new(), None, 0.0);
            if q.modo.de_video() {
                let caminho = if video.is_empty() {
                    PathBuf::from(&q.video_caminho)
                } else {
                    let ext = match midia::tipo(video) {
                        Some("video/mp4") => "mp4",
                        Some(_) => "webm",
                        None => return Err(midia_ruim("o vídeo do pedido não é MP4 nem WebM".into())),
                    };
                    copia = format!("obra/entrada.{ext}");
                    std::fs::create_dir_all(pasta.join("obra")).map_err(disco)?;
                    std::fs::write(pasta.join(&copia), video).map_err(disco)?;
                    pasta.join(&copia)
                };
                let i = midia::informacoes(&caminho).map_err(midia_ruim)?;
                (entrada, cadencia) = (Some((i.largura, i.altura, i.duracao_s)), i.fps);
            } else if let Some(b) = imagens.first() {
                let limpa = preparar_entrada(b, None).map_err(midia_ruim)?;
                let img = image::load_from_memory(&limpa).map_err(|e| midia_ruim(format!("a imagem não abre: {e}")))?;
                entrada = Some((img.width(), img.height(), 0.0));
            }
            let (mut q, quadros) = self.completar(q, m, entrada, cadencia)?;
            // a imagem de quem entra fica com a proporção dela; as do começo e do fim cobrem o quadro
            let recorte = (q.modo == Modo::Imagem).then_some((q.largura, q.altura));
            let mut entradas = Vec::new();
            for (i, b) in imagens.iter().enumerate() {
                let nome = format!("entrada-{}.png", i + 1);
                std::fs::write(pasta.join(&nome), preparar_entrada(b, recorte).map_err(midia_ruim)?).map_err(disco)?;
                entradas.push(nome);
            }
            // o sd-cli lê a semente com sinal
            q.semente = Some(q.semente.unwrap_or_else(|| crate::imagens::sortear(&novo)).min(i32::MAX as u32));
            Ok(TarefaVideo { id: id.clone(), pedido: q, quadros, origem: origem.into(), etapa: "na fila".into(), criada_ms: agora_ms() as u64, entradas, video: copia, ..Default::default() })
        })();
        let t = r.inspect_err(|_| {
            let _ = std::fs::remove_dir_all(&pasta);
        })?;
        self.gravar(&t);
        self.tarefas.lock().unwrap().insert(id.clone(), t.clone());
        let _ = self.mudancas.send(t.clone());
        self.comecar(&id, t.pedido.prioridade);
        Ok(t)
    }

    fn comecar(self: &Arc<Self>, id: &str, prioridade: i32) {
        let bandeira = Arc::new(AtomicBool::new(false));
        self.cancelar.lock().unwrap().insert(id.to_string(), bandeira.clone());
        self.fila.entrar(id, prioridade);
        let (eu, nome) = (self.clone(), id.to_string());
        let feito = std::thread::Builder::new().name(format!("video {id}")).spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| eu.rodar(&nome, &bandeira)));
            eu.terminar(&nome, r.unwrap_or_else(|_| Err(Falha::interna("a geração do vídeo falhou"))));
        });
        if feito.is_err() {
            self.terminar(id, Err(Falha::interna("não deu para começar a tarefa")));
        }
    }

    /// Espera a vez (e a imagem que estiver sendo gerada: a placa é uma só), roda e solta a vaga.
    fn rodar(&self, id: &str, bandeira: &AtomicBool) -> Result<(), Falha> {
        let parar = || bandeira.load(Ordering::Relaxed);
        while !self.fila.e_a_vez(id) || self.imagens.gerando() || self.ocupado.swap(true, Ordering::SeqCst) {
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
        let r = r.unwrap_or_else(|_| Err(Falha::interna("a geração do vídeo falhou")));
        if let Some(t) = t {
            self.medir(&t, &r, t0);
        }
        r
    }

    fn terminar(&self, id: &str, r: Result<(), Falha>) {
        self.cancelar.lock().unwrap().remove(id);
        self.fila.sair(id);
        // cancelada ainda na fila: a cópia do vídeo está lá
        let _ = std::fs::remove_dir_all(self.pasta_da_tarefa(id).join("obra"));
        let t = self.mudar(id, |t| {
            t.fim_ms = agora_ms() as u64;
            t.video.clear();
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
            self.registro.publicar(json!({ "tipo": "video", "tarefa": t.id, "estado": t.estado.nome(), "modo": t.pedido.modo.nome(), "modelo": t.pedido.modelo }));
        }
    }

    fn medir(&self, t: &TarefaVideo, r: &Result<(), Falha>, t0: Instant) {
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
            modelo: format!("{} (vídeo)", modelos::achar(&t.pedido.modelo).map_or(t.pedido.modelo.as_str(), |m| m.nome)),
            dispositivo: "vulkan".into(),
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

    /// Apaga a tarefa terminada e tudo o que é dela.
    pub fn apagar(&self, id: &str) -> Result<(), String> {
        let t = self.tarefa(id).ok_or("esta tarefa não existe")?;
        if !t.estado.terminou() {
            return Err("cancele a geração antes de apagar".into());
        }
        let pasta = self.pasta_da_tarefa(id);
        match std::fs::remove_dir_all(&pasta) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(format!("não deu para apagar {}: {e}", pasta.display())),
            _ => {}
        }
        self.tarefas.lock().unwrap().remove(id);
        Ok(())
    }
}
