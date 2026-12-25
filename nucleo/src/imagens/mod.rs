//! Imagens neste computador: de um texto, ou de imagens e um texto, com prompt positivo e negativo. Nada sai daqui ao
//! gerar: a rede só é usada para baixar os modelos, quando a pessoa pede. Os modelos, as licenças e as medidas estão em
//! `docs/IMAGENS.md`.
//!
//! Uma tarefa por vez (a placa é uma só e é dividida com a conversa); as outras esperam na fila. Cada uma fica em
//! `dados\imagens\tarefas\<id>\` com o pedido, as imagens de entrada e as que saíram.
//!
//! ```text
//! mod.rs ── pedido, fila, galeria       modelos.rs ── o catálogo, baixar e remover
//! gerar.rs ── roda o stable-diffusion.cpp  arquivos.rs ── endereços, tamanhos e SHA-256
//! residente.rs ── o modelo que fica carregado entre um pedido e outro
//! ```

pub(crate) mod arquivos;
pub(crate) mod gerar;
pub mod modelos;
pub(crate) mod residente;
#[cfg(test)]
pub(crate) mod testes;

use crate::desempenho::{Desempenho, Medida};
use crate::fila::Fila;
use crate::online::chamadas;
use crate::registro::{Registro, agora_ms};
use crate::saida::Falha;
use modelos::ModeloImagem;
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
/// o "modelo" de uma tarefa que só tira o fundo
const RECORTE: &str = "birefnet";
pub const MAX_QUANTIDADE: u32 = 8;
const LADO: std::ops::RangeInclusive<u32> = 256..=2048;

/// Como as imagens de entrada são usadas.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Modo {
    /// só o texto
    #[default]
    Texto,
    /// parte da primeira imagem e a refaz; `forca` diz quanto muda
    Imagem,
    /// o modelo olha as imagens e segue o texto (edição, junção)
    Referencia,
    /// tira o fundo da imagem (PNG transparente); sem texto nem modelo de imagem
    Recorte,
}

impl Modo {
    pub fn nome(self) -> &'static str {
        match self {
            Modo::Texto => "texto",
            Modo::Imagem => "imagem",
            Modo::Referencia => "referencia",
            Modo::Recorte => "recorte",
        }
    }
}

/// Zero ou vazio = o padrão do modelo.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct PedidoImagem {
    pub modelo: String,
    pub modo: Modo,
    pub positivo: String,
    pub negativo: String,
    pub largura: u32,
    pub altura: u32,
    pub passos: u32,
    pub guia: f32,
    /// 0 a 1, só no modo `imagem`: perto de 0 quase não muda, 1 ignora a imagem
    pub forca: f32,
    /// ausente = sorteada (e gravada aqui). A imagem N usa semente + N − 1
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
pub struct TarefaImagem {
    pub id: String,
    pub pedido: PedidoImagem,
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
    /// na pasta da tarefa: imagem-N.png
    pub imagens: Vec<String>,
}

pub struct Imagens {
    pasta: PathBuf,
    /// quem tem o programa e o modelo que tiram o fundo (um download próprio, dividido com o TRELLIS.2)
    pub(crate) tresd: Option<Arc<crate::tresd::Tresd>>,
    registro: Arc<Registro>,
    desempenho: Arc<Desempenho>,
    tarefas: Mutex<BTreeMap<String, TarefaImagem>>,
    cancelar: Mutex<HashMap<String, Arc<AtomicBool>>>,
    fila: Fila,
    mudancas: broadcast::Sender<TarefaImagem>,
    ocupado: AtomicBool,
    residente: Arc<residente::Residente>,
    baixando: Mutex<HashMap<&'static str, modelos::Baixando>>,
    escolhas: crate::nivel::Escolhas,
}

fn invalido(m: impl Into<String>) -> Falha {
    Falha::nova(ex::CodigoErro::PedidoInvalido, m)
}

/// O id vira nome de pasta: só o que `criar` gera.
pub(crate) fn id_valido(id: &str) -> bool {
    !id.is_empty() && id.len() < 80 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// Uma imagem de entrada pronta para o modelo: sem metadados e sem transparência (o fundo vira branco). No modo `imagem`,
/// recortada no centro para o tamanho pedido; como referência, com o lado maior em até 1024.
pub(crate) fn preparar_entrada(b: &[u8], recorte: Option<(u32, u32)>) -> Result<Vec<u8>, String> {
    use image::imageops::FilterType::Lanczos3;
    let limpa = crate::tresd::preparar_imagem(b)?;
    let img = image::load_from_memory(&limpa).map_err(|e| format!("a imagem não abre: {e}"))?.to_rgba8();
    let mut rgb = image::RgbImage::new(img.width(), img.height());
    for (d, o) in rgb.pixels_mut().zip(img.pixels()) {
        let a = u32::from(o[3]);
        *d = image::Rgb([0, 1, 2].map(|c| ((u32::from(o[c]) * a + 255 * (255 - a)) / 255) as u8));
    }
    let img = image::DynamicImage::ImageRgb8(rgb);
    let img = match recorte {
        Some((l, a)) => img.resize_to_fill(l, a, Lanczos3),
        None if img.width().max(img.height()) > 1024 => img.resize(1024, 1024, Lanczos3),
        None => img,
    };
    let mut saida = std::io::Cursor::new(Vec::new());
    img.write_to(&mut saida, image::ImageFormat::Png).map_err(|e| format!("a imagem não pôde ser convertida: {e}"))?;
    Ok(saida.into_inner())
}

impl Imagens {
    pub fn abrir(dados: &Path, tresd: Option<Arc<crate::tresd::Tresd>>, registro: Arc<Registro>, desempenho: Arc<Desempenho>) -> Arc<Self> {
        let pasta = dados.join("imagens");
        let mut tarefas = BTreeMap::new();
        for e in std::fs::read_dir(pasta.join("tarefas")).into_iter().flatten().flatten() {
            let Some(mut t) = std::fs::read(e.path().join("tarefa.json")).ok().and_then(|b| serde_json::from_slice::<TarefaImagem>(&b).ok()) else { continue };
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
                t.erro = "o motor fechou antes de a imagem ficar pronta".into();
            }
            tarefas.insert(t.id.clone(), t);
        }
        Arc::new(Self {
            pasta,
            tresd,
            registro,
            desempenho,
            tarefas: Mutex::new(tarefas),
            cancelar: Mutex::default(),
            fila: Fila::default(),
            mudancas: broadcast::channel(1024).0,
            ocupado: AtomicBool::new(false),
            residente: residente::Residente::novo(residente::PARADO),
            baixando: Mutex::default(),
            escolhas: crate::nivel::Escolhas::default(),
        })
    }

    /// Uma imagem está sendo gerada agora?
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
            .find(|m| modelos::achar(m).is_some_and(|m| modo.is_none_or(|x| m.faz(x)) && self.modelo_baixado(m)))
    }

    pub fn assinar(&self) -> broadcast::Receiver<TarefaImagem> {
        self.mudancas.subscribe()
    }

    /// Da mais nova para a mais antiga.
    pub fn tarefas(&self) -> Vec<TarefaImagem> {
        let mut v: Vec<_> = self.tarefas.lock().unwrap().values().filter(|t| t.origem != crate::testar::ORIGEM).cloned().collect();
        v.sort_by(|a, b| b.criada_ms.cmp(&a.criada_ms).then(b.id.cmp(&a.id)));
        v
    }

    pub fn tarefa(&self, id: &str) -> Option<TarefaImagem> {
        self.tarefas.lock().unwrap().get(id).cloned()
    }

    pub fn pasta_da_tarefa(&self, id: &str) -> PathBuf {
        self.pasta.join("tarefas").join(id)
    }

    /// Uma imagem da tarefa (só as que ela declara).
    pub fn arquivo(&self, id: &str, nome: &str) -> Option<PathBuf> {
        let t = self.tarefa(id)?;
        t.imagens.iter().chain(&t.entradas).any(|a| a == nome).then(|| self.pasta_da_tarefa(id).join(nome)).filter(|p| p.exists())
    }

    fn mudar(&self, id: &str, f: impl FnOnce(&mut TarefaImagem)) -> Option<TarefaImagem> {
        // grava e avisa ainda com a trava: fora dela, duas mudanças juntas podiam deixar em disco a mais velha
        let mut g = self.tarefas.lock().unwrap();
        let t = g.get_mut(id)?;
        f(t);
        let t = t.clone();
        self.gravar(&t);
        let _ = self.mudancas.send(t.clone());
        Some(t)
    }

    fn gravar(&self, t: &TarefaImagem) {
        let pasta = self.pasta_da_tarefa(&t.id);
        let tmp = pasta.join("tarefa.json.tmp");
        if std::fs::write(&tmp, serde_json::to_vec_pretty(t).unwrap_or_default()).is_ok() {
            let _ = std::fs::rename(&tmp, pasta.join("tarefa.json"));
        }
    }

    /// Confere o pedido e troca o que veio vazio pelo padrão do modelo.
    fn completar(&self, mut q: PedidoImagem, entradas: usize) -> Result<(PedidoImagem, &'static ModeloImagem), Falha> {
        let m = if q.modelo.is_empty() {
            let serve = |m: &&ModeloImagem| m.faz(q.modo);
            let todos = modelos::todos();
            let baixado = todos.iter().copied().filter(serve).find(|m| self.modelo_baixado(m));
            baixado.or_else(|| todos.iter().copied().find(serve)).ok_or_else(|| invalido("nenhum modelo faz isso"))?
        } else {
            modelos::achar(&q.modelo).ok_or_else(|| invalido(format!("modelo de imagem desconhecido: \"{}\"", q.modelo)))?
        };
        q.modelo = m.id.into();
        // antes de tudo: nem a fila vê um pedido assim
        let uso = if q.modo == Modo::Texto && entradas == 0 { crate::conteudo::Uso::Criar } else { crate::conteudo::Uso::Mudar };
        crate::conteudo::conferir(&q.positivo, &q.negativo, uso)?;
        if q.positivo.trim().is_empty() {
            return Err(invalido("descreva a imagem que você quer"));
        }
        if q.positivo.len() > MAX_TEXTO || q.negativo.len() > MAX_TEXTO {
            return Err(invalido(format!("o texto pode ter até {MAX_TEXTO} caracteres")));
        }
        if !m.negativo && !q.negativo.trim().is_empty() {
            return Err(invalido(format!("o {} não usa prompt negativo: diga no positivo o que você quer ver", m.nome)));
        }
        match q.modo {
            Modo::Texto if !m.texto => return Err(invalido(format!("o {} edita imagens: mande pelo menos uma", m.nome))),
            Modo::Texto if entradas > 0 => return Err(invalido("há imagem de entrada, mas o pedido é só de texto")),
            Modo::Imagem if !m.forca => return Err(invalido(format!("o {} não parte de uma imagem com força", m.nome))),
            Modo::Imagem if entradas != 1 => return Err(invalido("para partir de uma imagem, mande uma só")),
            Modo::Referencia if m.referencias == 0 => return Err(invalido(format!("o {} não usa imagens de referência", m.nome))),
            Modo::Referencia if entradas == 0 || entradas > m.referencias => return Err(invalido(format!("o {} usa de 1 a {} imagens", m.nome, m.referencias))),
            _ => {}
        }
        for (lado, padrao) in [(&mut q.largura, m.largura), (&mut q.altura, m.altura)] {
            *lado = if *lado == 0 { padrao } else { *lado };
            if !LADO.contains(lado) {
                return Err(invalido(format!("largura e altura vão de {} a {}", LADO.start(), LADO.end())));
            }
            *lado = (*lado / m.multiplo * m.multiplo).max(256);
        }
        if q.passos == 0 || m.passos_fixos {
            q.passos = m.passos;
        }
        if q.passos > 100 {
            return Err(invalido("passos: de 1 a 100"));
        }
        // sem negativo, o modelo é destilado: outra guia só estraga a imagem
        if q.guia == 0.0 || !m.negativo {
            q.guia = m.guia;
        }
        if !(1.0..=20.0).contains(&q.guia) {
            return Err(invalido("guia: de 1 a 20"));
        }
        if q.modo == Modo::Imagem {
            q.forca = if q.forca == 0.0 { m.forca_padrao } else { q.forca };
            if !(0.05..=1.0).contains(&q.forca) {
                return Err(invalido("força: de 0,05 a 1"));
            }
        } else {
            q.forca = 0.0;
        }
        q.quantidade = q.quantidade.max(1);
        if q.quantidade > MAX_QUANTIDADE {
            return Err(invalido(format!("até {MAX_QUANTIDADE} imagens por vez")));
        }
        Ok((q, m))
    }

    /// Cria a tarefa e volta na hora; o andamento chega por `assinar` (ou por `tarefa`).
    pub fn criar(self: &Arc<Self>, q: PedidoImagem, entradas: &[Vec<u8>], origem: &str) -> Result<TarefaImagem, Falha> {
        if q.modo == Modo::Recorte {
            if entradas.len() != 1 {
                return Err(invalido("para remover o fundo, mande uma imagem"));
            }
            if !self.comando_de_teste() && !self.tresd.as_ref().is_some_and(|t| t.recorte_pronto()) {
                return Err(Falha::nova(ex::CodigoErro::ModeloIndisponivel, "o recorte de fundo (BiRefNet) não está baixado: baixe na tela Modelos, aba Imagem").com_motivo("modelo_ausente"));
            }
            let limpa = crate::tresd::preparar_imagem(&entradas[0]).map_err(|m| Falha::nova(ex::CodigoErro::MidiaInvalida, m))?;
            let q = PedidoImagem { modelo: RECORTE.into(), modo: Modo::Recorte, positivo: "Remover o fundo".into(), quantidade: 1, prioridade: q.prioridade, ..Default::default() };
            return self.guardar(&chamadas::novo_id(), q, &[limpa], origem);
        }
        let (mut q, m) = self.completar(q, entradas.len())?;
        if !self.modelo_baixado(m) && !self.comando_de_teste() {
            return Err(Falha::nova(ex::CodigoErro::ModeloIndisponivel, format!("o {} não está baixado: baixe na tela Modelos, aba Imagem", m.nome)).com_motivo("modelo_ausente"));
        }
        let recorte = (q.modo == Modo::Imagem).then_some((q.largura, q.altura));
        let prontas: Vec<Vec<u8>> = entradas.iter().map(|b| preparar_entrada(b, recorte)).collect::<Result<_, _>>().map_err(|m| Falha::nova(ex::CodigoErro::MidiaInvalida, m))?;
        let novo = chamadas::novo_id();
        // o sd-cli lê a semente com sinal; sobra espaço para as outras imagens do lote
        q.semente = Some(q.semente.unwrap_or_else(|| sortear(&novo)).min(i32::MAX as u32 - MAX_QUANTIDADE));
        self.guardar(&novo, q, &prontas, origem)
    }

    /// Grava a tarefa nova com as entradas e a põe na fila.
    fn guardar(self: &Arc<Self>, novo: &str, q: PedidoImagem, prontas: &[Vec<u8>], origem: &str) -> Result<TarefaImagem, Falha> {
        let id = format!("img-{novo}");
        let pasta = self.pasta_da_tarefa(&id);
        let disco = |e: std::io::Error| Falha::interna(format!("não deu para gravar a tarefa em {}: {e}", pasta.display()));
        std::fs::create_dir_all(&pasta).map_err(disco)?;
        let mut nomes = Vec::new();
        for (i, b) in prontas.iter().enumerate() {
            let nome = format!("entrada-{}.png", i + 1);
            std::fs::write(pasta.join(&nome), b).map_err(disco)?;
            nomes.push(nome);
        }
        let t = TarefaImagem { id: id.clone(), pedido: q, origem: origem.into(), etapa: "na fila".into(), criada_ms: agora_ms() as u64, entradas: nomes, ..Default::default() };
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
        let feito = std::thread::Builder::new().name(format!("imagem {id}")).spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| eu.rodar(&nome, &bandeira)));
            eu.terminar(&nome, r.unwrap_or_else(|_| Err(Falha::interna("a geração da imagem falhou"))));
        });
        if feito.is_err() {
            self.terminar(id, Err(Falha::interna("não deu para começar a tarefa")));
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
        let r = r.unwrap_or_else(|_| Err(Falha::interna("a geração da imagem falhou")));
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
            self.registro.publicar(json!({ "tipo": "imagens", "tarefa": t.id, "estado": t.estado.nome(), "modelo": t.pedido.modelo }));
        }
    }

    fn medir(&self, t: &TarefaImagem, r: &Result<(), Falha>, t0: Instant) {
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
            modelo: format!("{} (imagem)", modelos::achar(&t.pedido.modelo).map_or(t.pedido.modelo.as_str(), |m| m.nome)),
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

    /// Apaga uma imagem do lote; com a última, sai a tarefa inteira.
    pub fn apagar_imagem(&self, id: &str, nome: &str) -> Result<(), String> {
        let t = self.tarefa(id).ok_or("esta tarefa não existe")?;
        if !t.imagens.iter().any(|a| a == nome) {
            return Err("esta imagem não existe".into());
        }
        if t.imagens.len() == 1 {
            return self.apagar(id);
        }
        let p = self.pasta_da_tarefa(id).join(nome);
        match std::fs::remove_file(&p) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(format!("não deu para apagar {}: {e}", p.display())),
            _ => {}
        }
        self.mudar(id, |t| t.imagens.retain(|a| a != nome));
        Ok(())
    }
}

/// Uma semente a partir do id novo (que já é único).
pub(crate) fn sortear(id: &str) -> u32 {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write(id.as_bytes());
    (h.finish() >> 33) as u32
}
