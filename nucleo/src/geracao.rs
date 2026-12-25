//! Uma geração, do prompt ao último token.
//!
//! 1. monta o prompt da sessão pelo template e acha o maior prefixo que já está no KV (D2): só o resto
//!    passa pelo modelo; o que não dá para cortar (convolução, regra delta) recomeça do zero;
//! 2. prefill em blocos, conferindo o cancelamento entre um bloco e outro (D11);
//! 3. decode: amostra, solta o texto token a token sem cortar caractere, separa o raciocínio, para nos
//!    tokens de fim e nos textos de parada;
//! 4. guarda a resposta na sessão e devolve as métricas.
//!
//! A telemetria de depuração (camada a camada, candidatos, entropia) só é calculada quando o nível de
//! detalhe pede (D6): no `NENHUM`, o decode é só forward + argmax.

use crate::config::NivelDetalhe;
use crate::contexto::Contexto;
use crate::registro::Registro;
use crate::restricao::Restricao;
use crate::saida::{Falha, Saida};
use crate::sessao::{Mensagem, Sessao, montar_prompt, prefixo_comum};
use motor::comum::{Calculo, Cpu, Estado, ModeloLLM, Observador};
use motor::precisao::{Medidor, Modo, Simulado};
use protocolo::externo as ex;
use protocolo::v1;
use serde_json::json;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Opções que só o painel usa.
#[derive(Clone, Debug, Default)]
pub struct Depuracao {
    /// "" | bf16 | fp16 | int8 | gpu
    pub comparar_precisao: String,
    pub camadas_no_decode: bool,
}

/// Um pedido de geração, já com tudo resolvido, pronto para o executor.
pub struct PedidoGeracao {
    pub id: String,
    /// "painel" | "grpc:<cliente>"
    pub origem: String,
    pub parametros: ex::Parametros,
    pub depuracao: Depuracao,
    pub saida: Saida,
    pub cancelado: Arc<AtomicBool>,
    pub chegada: Instant,
    /// a pergunta e a resposta não ficam no histórico (a geração automática da sessão ao vivo)
    pub efemero: bool,
    /// as ferramentas internas que este pedido quer (`None` = o padrão da sessão, senão o da configuração)
    pub ferramentas_internas: Option<ex::FerramentasInternas>,
    /// o pedido traz a conversa inteira, e a sessão guarda o KV dela (`conversa.rs`)
    pub conversa: Option<crate::conversa::NovaConversa>,
}

impl PedidoGeracao {
    pub fn cancelado(&self) -> bool {
        self.cancelado.load(Ordering::Relaxed) || self.saida.fechada()
    }
}

/// Os parâmetros que valem: os do pedido, senão os da sessão, senão os do motor.
#[derive(Clone, Debug)]
pub struct Parametros {
    pub max_tokens: u32,
    pub temperatura: f32,
    pub top_k: usize,
    pub top_p: f32,
    pub semente: u64,
    pub pensar: bool,
    pub parar_em: Vec<String>,
    pub detalhe: NivelDetalhe,
    pub esquema_json: String,
    pub candidatos: usize,
}

pub fn resolver(pedido: &ex::Parametros, sessao: &ex::Parametros, detalhe_padrao: NivelDetalhe) -> Parametros {
    let detalhe = pedido.detalhe.or(sessao.detalhe).and_then(|d| ex::Detalhe::try_from(d).ok()).map(|d| match d {
        ex::Detalhe::Nenhum => NivelDetalhe::Nenhum,
        ex::Detalhe::Basico => NivelDetalhe::Basico,
        ex::Detalhe::Depuracao => NivelDetalhe::Depuracao,
    });
    Parametros {
        max_tokens: pedido.max_tokens.or(sessao.max_tokens).filter(|&n| n > 0).unwrap_or(256),
        temperatura: pedido.temperatura.or(sessao.temperatura).unwrap_or(0.0).max(0.0),
        top_k: pedido.top_k.or(sessao.top_k).unwrap_or(0) as usize,
        top_p: pedido.top_p.or(sessao.top_p).unwrap_or(0.0),
        semente: pedido.semente.or(sessao.semente).unwrap_or(0),
        // com esquema JSON a resposta é só o JSON: sem raciocínio antes
        pensar: pedido.pensar.or(sessao.pensar).unwrap_or(false) && pedido.esquema_json.is_empty() && sessao.esquema_json.is_empty(),
        parar_em: if pedido.parar_em.is_empty() { sessao.parar_em.clone() } else { pedido.parar_em.clone() },
        detalhe: detalhe.unwrap_or(detalhe_padrao),
        esquema_json: if pedido.esquema_json.is_empty() { sessao.esquema_json.clone() } else { pedido.esquema_json.clone() },
        candidatos: pedido.candidatos.or(sessao.candidatos).filter(|&n| n > 0).unwrap_or(5) as usize,
    }
}

// ─── registro de depuração ───────────────────────────────────────────────────────────────────────

/// Numera e carimba os eventos de depuração de um pedido e os põe no registro (o painel acompanha).
pub struct Emissor<'a> {
    reg: &'a Registro,
    pedido_id: String,
    seq: u64,
    inicio: Instant,
    pub ativo: bool,
    pub depuracao: bool,
}

impl<'a> Emissor<'a> {
    pub fn novo(reg: &'a Registro, pedido_id: &str, detalhe: NivelDetalhe, inicio: Instant) -> Self {
        Self {
            reg,
            pedido_id: pedido_id.to_string(),
            seq: 0,
            inicio,
            ativo: detalhe != NivelDetalhe::Nenhum,
            depuracao: detalhe == NivelDetalhe::Depuracao,
        }
    }

    pub fn emitir(&mut self, tipo: v1::evento::Tipo) {
        if !self.ativo {
            return;
        }
        self.seq += 1;
        let ev = v1::Evento { pedido_id: self.pedido_id.clone(), seq: self.seq, t_ms: ms(self.inicio.elapsed()), tipo: Some(tipo) };
        self.reg.publicar(json!({ "tipo": "evento", "pedido_id": self.pedido_id, "evento": ev }));
    }

    pub fn etapa(&mut self, categoria: &str, nome: &str, detalhe: String, duracao: Duration) {
        if !self.ativo {
            return;
        }
        self.emitir(v1::evento::Tipo::Etapa(v1::Etapa { categoria: categoria.into(), nome: nome.into(), detalhe, duracao_ms: ms(duracao) }));
    }
}

pub fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

/// Observador que vira eventos `Camada` (e, se pedido, guarda as saídas para comparar precisão).
struct ObsEventos<'a, 'b> {
    em: Option<&'a mut Emissor<'b>>,
    fase: &'static str,
    passo: u32,
    tipos: &'a [String],
    guardar: Option<Vec<Vec<f32>>>,
}

impl Observador for ObsEventos<'_, '_> {
    fn camada(&mut self, indice: usize, saida: &[f32], duracao: Duration, partes: &[(&'static str, Duration)]) {
        if let Some(g) = self.guardar.as_mut() {
            g.push(saida.to_vec());
        }
        let Some(em) = self.em.as_deref_mut() else { return };
        let n = saida.len() as f32;
        let media = saida.iter().sum::<f32>() / n;
        let desvio = (saida.iter().map(|v| (v - media) * (v - media)).sum::<f32>() / n).sqrt();
        em.emitir(v1::evento::Tipo::Camada(v1::Camada {
            fase: self.fase.into(),
            passo: self.passo,
            indice: indice as u32,
            tipo: if indice == 0 { "embedding".into() } else { self.tipos[indice - 1].clone() },
            ms: ms(duracao),
            partes: partes.iter().map(|(nome, d)| v1::Parte { nome: (*nome).into(), ms: ms(*d) }).collect(),
            norma: saida.iter().map(|v| v * v).sum::<f32>().sqrt(),
            media,
            desvio,
            max_abs: saida.iter().fold(0.0f32, |a, v| a.max(v.abs())),
        }));
    }
}

// ─── texto em fluxo ──────────────────────────────────────────────────────────────────────────────

/// Um pedaço de texto pronto para sair.
#[derive(Debug, PartialEq)]
pub struct Pedaco {
    pub texto: String,
    pub pensamento: bool,
}

/// Transforma os tokens gerados em texto, em fluxo: nunca solta um caractere pela metade, separa o
/// raciocínio, segura o fim do texto que pode ser o começo de um texto de parada, e junta o que está entre
/// os marcadores de chamada de ferramenta.
pub struct Fluxo {
    ids: Vec<u32>,
    ini: usize,
    lido: usize,
    pub pensando: bool,
    pulando_canal: bool,
    pub resposta: String,
    pub pensamento: String,
    parar_em: Vec<String>,
    pendente: String,
    pub parou: bool,
    pub em_ferramenta: bool,
    pub ferramenta_bruta: String,
    pub chamadas_brutas: Vec<String>,
    /// modelo sem marcador de chamada (Llama 3): as ferramentas oferecidas; enquanto o começo da resposta parece
    /// uma chamada em JSON, o texto fica segurado (não sai como delta) — `None` = não se aplica
    pub chamada_em_texto: Option<Vec<ex::Ferramenta>>,
    segurado: String,
    decidido: bool,
    /// as chamadas achadas no texto (Llama 3), já interpretadas
    pub chamadas_texto: Vec<(String, String)>,
}

impl Fluxo {
    pub fn novo(parar_em: Vec<String>, pensando: bool) -> Self {
        Self {
            ids: Vec::new(),
            ini: 0,
            lido: 0,
            pensando,
            pulando_canal: false,
            resposta: String::new(),
            pensamento: String::new(),
            parar_em: parar_em.into_iter().filter(|s| !s.is_empty()).collect(),
            pendente: String::new(),
            parou: false,
            em_ferramenta: false,
            ferramenta_bruta: String::new(),
            chamadas_brutas: Vec::new(),
            chamada_em_texto: None,
            segurado: String::new(),
            decidido: false,
            chamadas_texto: Vec::new(),
        }
    }

    fn reiniciar_decodificacao(&mut self) {
        self.ids.clear();
        self.ini = 0;
        self.lido = 0;
    }

    /// O texto novo que `id` acrescenta (vazio se ainda falta um pedaço do caractere).
    fn decodificar(&mut self, ctx: &Contexto, id: u32) -> String {
        self.ids.push(id);
        let antes = ctx.tok.decode(&self.ids[self.ini..self.lido], false).unwrap_or_default();
        let agora = ctx.tok.decode(&self.ids[self.ini..], false).unwrap_or_default();
        if agora.len() > antes.len() && !agora.ends_with('\u{FFFD}') && agora.is_char_boundary(antes.len()) {
            let novo = agora[antes.len()..].to_string();
            self.ini = self.lido;
            self.lido = self.ids.len();
            novo
        } else {
            String::new()
        }
    }

    /// Um token gerado → os pedaços de texto que já podem sair.
    pub fn empurrar(&mut self, ctx: &Contexto, id: u32) -> Vec<Pedaco> {
        let m = &ctx.marcadores;
        let mut saida = Vec::new();
        if Some(id) == m.pensar_abre {
            self.soltar_pendente(&mut saida);
            self.pensando = true;
            self.pulando_canal = m.pensar_com_canal;
            self.reiniciar_decodificacao();
            return saida;
        }
        if Some(id) == m.pensar_fecha {
            self.pensando = false;
            self.pulando_canal = false;
            self.reiniciar_decodificacao();
            return saida;
        }
        if Some(id) == m.ferramenta_abre {
            self.soltar_pendente(&mut saida);
            // sem marcador de fechamento (Ministral), um novo `[TOOL_CALLS]` encerra a chamada anterior
            if self.em_ferramenta && !self.ferramenta_bruta.trim().is_empty() {
                self.chamadas_brutas.push(std::mem::take(&mut self.ferramenta_bruta));
            }
            self.em_ferramenta = true;
            self.ferramenta_bruta.clear();
            self.reiniciar_decodificacao();
            return saida;
        }
        if Some(id) == m.ferramenta_fecha {
            if self.em_ferramenta {
                self.chamadas_brutas.push(std::mem::take(&mut self.ferramenta_bruta));
            }
            self.em_ferramenta = false;
            self.reiniciar_decodificacao();
            return saida;
        }
        if ctx.especiais.contains(&id) {
            // dentro da chamada, o especial faz parte da sintaxe (o `<|"|>` do Gemma delimita texto)
            if self.em_ferramenta {
                self.ferramenta_bruta.push_str(&ctx.texto_token(id));
                self.reiniciar_decodificacao();
            }
            return saida;
        }
        let mut texto = self.decodificar(ctx, id);
        if texto.is_empty() {
            return saida;
        }
        if self.em_ferramenta {
            self.ferramenta_bruta.push_str(&texto);
            return saida;
        }
        if self.pensando {
            if self.pulando_canal {
                // Gemma: "<|channel>thought\n…" — o nome do canal até o \n não é raciocínio
                match texto.find('\n') {
                    Some(i) => {
                        texto = texto[i + 1..].to_string();
                        self.pulando_canal = false;
                    }
                    None => return saida,
                }
            }
            if !texto.is_empty() {
                self.pensamento.push_str(&texto);
                saida.push(Pedaco { texto, pensamento: true });
            }
            return saida;
        }
        // Llama 3: a chamada vem em JSON no texto — segura enquanto o começo parece uma chamada
        if let Some(ferramentas) = &self.chamada_em_texto
            && !self.decidido
        {
            self.segurado.push_str(&texto);
            if crate::ferramentas::talvez_chamada_em_texto(&self.segurado, ferramentas) {
                return saida;
            }
            self.decidido = true;
            texto = std::mem::take(&mut self.segurado);
        }
        self.pendente.push_str(&texto);
        self.conferir_parada(&mut saida);
        saida
    }

    fn conferir_parada(&mut self, saida: &mut Vec<Pedaco>) {
        if self.parar_em.is_empty() {
            self.soltar_pendente(saida);
            return;
        }
        // achou um texto de parada? solta o que vem antes e para
        if let Some(i) = self.parar_em.iter().filter_map(|s| self.pendente.find(s.as_str())).min() {
            let antes = self.pendente[..i].to_string();
            self.pendente.clear();
            if !antes.is_empty() {
                self.resposta.push_str(&antes);
                saida.push(Pedaco { texto: antes, pensamento: false });
            }
            self.parou = true;
            return;
        }
        // segura o maior final que pode ser o começo de um texto de parada
        let mut segurar = 0;
        for s in &self.parar_em {
            for n in (1..s.len()).rev() {
                if s.is_char_boundary(n) && self.pendente.ends_with(&s[..n]) {
                    segurar = segurar.max(n);
                    break;
                }
            }
        }
        let corte = self.pendente.len() - segurar;
        if corte > 0 {
            let pronto: String = self.pendente.drain(..corte).collect();
            self.resposta.push_str(&pronto);
            saida.push(Pedaco { texto: pronto, pensamento: false });
        }
    }

    fn soltar_pendente(&mut self, saida: &mut Vec<Pedaco>) {
        if !self.pendente.is_empty() {
            let t = std::mem::take(&mut self.pendente);
            self.resposta.push_str(&t);
            saida.push(Pedaco { texto: t, pensamento: false });
        }
    }

    /// Fim da geração: o que estava segurado sai — ou vira chamada (a captura sem fechamento do Ministral; o
    /// JSON no texto do Llama 3).
    pub fn terminar(&mut self) -> Vec<Pedaco> {
        let mut saida = Vec::new();
        if self.em_ferramenta && !self.ferramenta_bruta.trim().is_empty() {
            self.chamadas_brutas.push(std::mem::take(&mut self.ferramenta_bruta));
            self.em_ferramenta = false;
        }
        if let Some(ferramentas) = &self.chamada_em_texto
            && !self.decidido
            && !self.segurado.is_empty()
        {
            let chamadas = crate::ferramentas::chamadas_em_texto(&self.segurado, ferramentas);
            if chamadas.is_empty() {
                let t = std::mem::take(&mut self.segurado);
                self.pendente.push_str(&t);
            } else {
                self.chamadas_texto = chamadas;
                self.segurado.clear();
            }
        }
        if !self.parou {
            self.soltar_pendente(&mut saida);
        }
        saida
    }
}

/// O prompt termina dentro de um raciocínio aberto (ex.: Qwen com `<think>` no começo da resposta)?
fn comeca_pensando(ctx: &Contexto, ids: &[u32]) -> bool {
    let (Some(a), Some(f)) = (ctx.marcadores.pensar_abre, ctx.marcadores.pensar_fecha) else { return false };
    let ultima_abre = ids.iter().rposition(|&i| i == a);
    let ultima_fecha = ids.iter().rposition(|&i| i == f);
    match (ultima_abre, ultima_fecha) {
        (Some(x), Some(y)) => x > y,
        (Some(_), None) => true,
        _ => false,
    }
}

// ─── a geração ───────────────────────────────────────────────────────────────────────────────────

/// Tokens por bloco no prefill: entre um bloco e outro confere o cancelamento.
const BLOCO_PREFILL: usize = 64;

/// Resultado de uma geração.
#[derive(Debug)]
pub struct Resultado {
    pub fim: ex::Fim,
    /// as chamadas a ferramentas INTERNAS (o motor executa e gera de novo); as do cliente vão em `fim.chamadas`
    pub chamadas_internas: Vec<ex::ChamadaFerramenta>,
    /// a placa encheu no meio da resposta e ela terminou na CPU, com os pesos da RAM (o KV da sessão já é da CPU)
    pub na_ram: bool,
}

/// Faltou memória na placa durante a conta.
#[derive(Debug)]
pub(crate) struct PlacaCheia;

/// Roda `f`; se a placa ficou sem memória (os forwards avisam com pânico), devolve `PlacaCheia` em vez de derrubar o
/// modelo. Qualquer outro pânico segue adiante.
pub(crate) fn com_placa_cheia<T>(f: impl FnOnce() -> T) -> Result<T, PlacaCheia> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).map_err(|p| {
        let texto = p.downcast_ref::<String>().map(String::as_str).or_else(|| p.downcast_ref::<&str>().copied()).unwrap_or_default();
        if !e_placa_cheia(texto) {
            std::panic::resume_unwind(p);
        }
        PlacaCheia
    })
}

pub(crate) fn e_placa_cheia(texto: &str) -> bool {
    texto.contains("out of memory")
}

/// Refaz do zero, em `calc`, a memória do prompt e do que já foi gerado. `None` = cancelado no meio.
fn refazer(ctx: &Contexto, calc: &dyn Calculo, prompt: &crate::sessao::Prompt, gerados: &[u32], p: &PedidoGeracao) -> Option<(Estado, Vec<f32>)> {
    let mut estado = ctx.modelo.novo_estado();
    let mut logits = Vec::new();
    let n = prompt.ids.len();
    for ini in (0..n).step_by(BLOCO_PREFILL) {
        if p.cancelado() {
            return None;
        }
        logits = crate::multimodal::alimentar_faixa(ctx, calc, prompt, ini, (ini + BLOCO_PREFILL).min(n), &mut estado);
    }
    for bloco in gerados.chunks(BLOCO_PREFILL) {
        if p.cancelado() {
            return None;
        }
        logits = ctx.modelo.forward(calc, bloco, &mut estado, None);
    }
    Some((estado, logits))
}

/// Gera a resposta para a sessão (que já tem a mensagem nova). Os deltas vão para `p.saida`.
/// `entre_tokens` roda entre um bloco do prefill e outro e entre um token e outro: é onde os Escolher urgentes
/// furam a fila (cada um com a sua própria memória; esta geração retoma do ponto em que estava).
pub fn gerar(ctx: &Contexto, s: &mut Sessao, p: &PedidoGeracao, reg: &Registro, detalhe_padrao: NivelDetalhe, entre_tokens: &dyn Fn(&Contexto), liberar: &dyn Fn()) -> Result<Resultado, Falha> {
    let inicio = Instant::now();
    let espera_fila = inicio.duration_since(p.chegada);
    let mut par = resolver(&p.parametros, &s.parametros, detalhe_padrao);
    let m = ctx.modelo.as_ref();
    let mut em = Emissor::novo(reg, &p.id, par.detalhe, p.chegada);
    em.etapa(
        "pedido",
        "recebido",
        format!(
            "modelo {} · {} · sessão {} · {} mensagens · max_tokens {} · temperatura {} · top_k {} · top_p {} · semente {} · pensar {} · fila {:.1} ms",
            ctx.nome,
            ctx.dispositivo,
            s.id,
            s.mensagens.len(),
            par.max_tokens,
            par.temperatura,
            par.top_k,
            par.top_p,
            par.semente,
            par.pensar,
            ms(espera_fila)
        ),
        espera_fila,
    );

    // 1) prompt
    let t = Instant::now();
    let oferecidas = s.oferecidas();
    let prompt = montar_prompt(ctx, &s.system_efetivo(), &s.mensagens, &oferecidas, par.pensar, true).map_err(|e| Falha::nova(ex::CodigoErro::PedidoInvalido, format!("{e:#}")))?;
    let d_prompt = t.elapsed();
    if em.ativo {
        em.etapa("template", "chat_template.jinja renderizado", prompt.texto.clone(), d_prompt);
        let lista = if em.depuracao {
            prompt.ids.iter().enumerate().map(|(i, id)| format!("{i:>4}  {id:>7}  {:?}", ctx.texto_token(*id))).collect::<Vec<_>>().join("\n")
        } else {
            String::new()
        };
        em.etapa("tokenizacao", &format!("{} tokens", prompt.ids.len()), lista, Duration::ZERO);
    }
    // numa conversa, a resposta fica com o que sobra da janela
    if p.conversa.is_some()
        && let Some(sobra) = crate::conversa::cabe_de_resposta(s, ctx.contexto_max, prompt.ids.len())
    {
        if sobra < 64 {
            return Err(Falha::nova(
                ex::CodigoErro::ContextoExcedido,
                format!("o pedido tem {} tokens e não cabe no contexto do modelo, nem compactado: mande menos arquivos ou menos ferramentas", prompt.ids.len()),
            ));
        }
        par.max_tokens = par.max_tokens.min(sobra);
    }
    if ctx.contexto_max > 0 && prompt.ids.len() as u64 + u64::from(par.max_tokens) > u64::from(ctx.contexto_max) {
        return Err(Falha::nova(
            ex::CodigoErro::ContextoExcedido,
            format!("a conversa tem {} tokens e o modelo aceita {} (com a resposta): feche a sessão ou abra outra", prompt.ids.len(), ctx.contexto_max),
        ));
    }

    // 1b) imagens: passam pela torre de visão (uma vez por imagem)
    if !prompt.midias.is_empty() {
        let t = Instant::now();
        crate::multimodal::preparar_midias(ctx, &prompt)?;
        em.etapa("visao", &format!("{} imagem(ns) pela torre de visão", prompt.midias.len()), prompt.midias.iter().map(|(_, n, m)| format!("{}×{} → {n} tokens", m.largura, m.altura)).collect::<Vec<_>>().join("\n"), t.elapsed());
    }

    // 2) reaproveitar o KV: o maior prefixo comum já está processado
    let tinha = s.chaves.len();
    let (mut estado, comum) = alinhar(ctx, s, &prompt.chaves);
    let novos = &prompt.ids[comum..];
    // recorrentes: um instantâneo no fim do histórico, para o próximo turno recomeçar dele
    let ponto = if estado.truncavel() { None } else { fim_do_historico(ctx, s, par.pensar, &prompt).filter(|&p| p > comum) };
    em.etapa(
        "estado",
        &format!("{comum} tokens reaproveitados do KV, {} novos", novos.len()),
        format!(
            "o KV tinha {tinha} posições; prefixo comum {comum}; {}; memória de geração {}",
            if estado.truncavel() { "KV cortável (só atenção)".to_string() } else { format!("estado recorrente: instantâneo em {ponto:?}") },
            crate::sistema::humano(estado.bytes() as u64)
        ),
        Duration::ZERO,
    );

    // 3) prefill
    let medidor = Medidor::novo(ctx.calc.as_ref());
    let t_prefill = Instant::now();
    let mut logits = Vec::new();
    if em.depuracao && ponto.is_none() {
        // depuração: um forward só, camada a camada (é o que o painel mostra)
        let tipos = ctx.tipos.clone();
        let mut obs = ObsEventos { em: Some(&mut em), fase: "prefill", passo: 0, tipos: &tipos, guardar: None };
        logits = crate::multimodal::alimentar(ctx, &medidor, &prompt, comum, &mut estado, Some(&mut obs as &mut dyn Observador));
    } else {
        let mut ini = comum;
        while ini < prompt.ids.len() {
            entre_tokens(ctx);
            if p.cancelado() {
                s.estado = Some(estado);
                s.chaves.extend_from_slice(&prompt.chaves[comum..ini]);
                return Err(Falha::nova(ex::CodigoErro::Cancelado, "pedido cancelado"));
            }
            let mut fim = (ini + BLOCO_PREFILL).min(prompt.ids.len());
            if let Some(pt) = ponto
                && ini < pt
            {
                fim = fim.min(pt);
            }
            logits = crate::multimodal::alimentar_faixa(ctx, &medidor, &prompt, ini, fim, &mut estado);
            ini = fim;
            if Some(ini) == ponto
                && let Some(copia) = estado.clonar()
            {
                s.instantaneo = Some((ini, copia));
            }
        }
    }
    s.chaves.extend_from_slice(&prompt.chaves[comum..]);
    let d_prefill = t_prefill.elapsed();
    let (_, flops_prefill, chamadas) = medidor.leitura();
    if em.ativo {
        em.etapa(
            "prefill",
            &format!("{} tokens", novos.len()),
            format!(
                "{:.1} ms · {:.1} tok/s · lineares: {} chamadas, {:.2} GFLOP · memória de geração: {}",
                ms(d_prefill),
                novos.len() as f64 / d_prefill.as_secs_f64().max(1e-9),
                chamadas,
                flops_prefill as f64 / 1e9,
                crate::sistema::humano(estado.bytes() as u64)
            ),
            d_prefill,
        );
    }

    // 3b) precisão (só o painel pede)
    if em.depuracao && !p.depuracao.comparar_precisao.is_empty() {
        let tipos = ctx.tipos.clone();
        if p.depuracao.comparar_precisao == "gpu" {
            if ctx.dispositivo == "cpu" {
                return Err(Falha::nova(ex::CodigoErro::PedidoInvalido, "comparar com a GPU exige o modelo carregado numa GPU"));
            }
            comparar_precisao(m, &prompt.ids, ctx.calc.as_ref(), "gpu", &tipos, &mut em);
        } else if let Some(modo) = Modo::de(&p.depuracao.comparar_precisao) {
            comparar_precisao(m, &prompt.ids, &Simulado(modo), &p.depuracao.comparar_precisao, &tipos, &mut em);
        }
    }

    // 4) decode
    let mut restricao = if par.esquema_json.is_empty() {
        None
    } else {
        Some(Restricao::json(ctx, &par.esquema_json).map_err(|e| Falha::nova(ex::CodigoErro::EsquemaInvalido, format!("esquema JSON inválido: {e:#}")))?)
    };
    let mut rng = Rng::novo(if par.semente == 0 { 0x9e37_79b9_7f4a_7c15 } else { par.semente });
    let mut fluxo = Fluxo::novo(par.parar_em.clone(), comeca_pensando(ctx, &prompt.ids));
    if (ctx.marcadores.ferramenta_abre.is_none() || ctx.marcadores.chamada_xml_solta) && !oferecidas.is_empty() {
        fluxo.chamada_em_texto = Some(oferecidas.clone());
    }
    let (mut gerados, mut motivo) = (0u32, "limite");
    let mut ttft: Option<Duration> = None;
    let mut forward_ms = ms(d_prefill);
    let t_decode = Instant::now();
    medidor.zerar();
    let mut indice_delta = 0u32;
    // D7: guloso, sem esquema e sem telemetria — o argmax é feito onde o modelo roda (na placa, desce só o id)
    let guloso_no_modelo = par.temperatura <= 0.0 && restricao.is_none() && !em.ativo && !p.depuracao.camadas_no_decode;
    let mut proximo: Option<u32> = None;
    let medidor_cpu = Medidor::novo(&Cpu);
    let mut na_ram = false;
    let mut ids_gerados: Vec<u32> = Vec::new();
    for passo in 0..par.max_tokens {
        entre_tokens(ctx);
        if p.cancelado() {
            motivo = "cancelado";
            break;
        }
        let ta = Instant::now();
        let (id, prob_amostragem) = match proximo.take() {
            Some(id) => (id, 1.0),
            None => {
                if let Some(r) = restricao.as_mut() {
                    r.mascarar(&mut logits);
                }
                amostrar(&logits, par.temperatura, par.top_k, par.top_p, &mut rng)
            }
        };
        ttft.get_or_insert_with(|| p.chegada.elapsed());
        if em.ativo {
            emitir_token(ctx, &mut em, &logits, id, prob_amostragem, passo, &estado, &fluxo, par.candidatos, forward_ms, ta.elapsed());
        }
        let restricao_terminou = restricao.as_mut().is_some_and(|r| r.aceitar(id));
        if ctx.fim.contains(&id) {
            motivo = "fim";
            break;
        }
        gerados += 1;
        for pedaco in fluxo.empurrar(ctx, id) {
            p.saida.delta(ex::Delta {
                pedido_id: p.id.clone(),
                sessao_id: if s.avulsa { String::new() } else { s.id.clone() },
                texto: pedaco.texto,
                pensamento: pedaco.pensamento,
                indice: indice_delta,
            });
            indice_delta += 1;
        }
        if fluxo.parou {
            motivo = "parada";
            break;
        }
        // o JSON fechou: não precisa de mais nada
        if restricao_terminou {
            motivo = "fim";
            break;
        }
        let tf = Instant::now();
        ids_gerados.push(id);
        let calc = if na_ram { &medidor_cpu } else { &medidor };
        let feito = com_placa_cheia(|| {
            proximo = if guloso_no_modelo { m.proximo_guloso(calc, id, &mut estado) } else { None };
            if proximo.is_none() {
                logits = if p.depuracao.camadas_no_decode && em.depuracao {
                    let tipos = ctx.tipos.clone();
                    let mut obs = ObsEventos { em: Some(&mut em), fase: "decode", passo: passo + 1, tipos: &tipos, guardar: None };
                    m.forward(calc, &[id], &mut estado, Some(&mut obs))
                } else {
                    m.forward(calc, &[id], &mut estado, None)
                };
            }
        });
        if feito.is_err() {
            // a placa encheu no meio da resposta: solta a memória desta conversa e das paradas e refaz na placa; se
            // ainda falta, continua na CPU com os pesos da RAM. O texto que já saiu continua valendo
            proximo = None;
            estado = m.novo_estado();
            s.instantaneo = None;
            liberar();
            let refeito = com_placa_cheia(|| refazer(ctx, &medidor, &prompt, &ids_gerados, p));
            if refeito.is_err() && !crate::nivel::usar_ram() {
                // sem a RAM, a resposta para aqui; o que já saiu vale
                s.chaves.clear();
                estado = m.novo_estado();
                motivo = "limite";
                break;
            }
            let refeito = refeito.unwrap_or_else(|PlacaCheia| {
                na_ram = true;
                refazer(ctx, &medidor_cpu, &prompt, &ids_gerados, p)
            });
            em.etapa(
                "memoria",
                if na_ram { "a placa encheu: a resposta continua na RAM" } else { "a placa encheu: liberada a memória das conversas paradas" },
                String::new(),
                tf.elapsed(),
            );
            let Some((e, l)) = refeito else {
                s.chaves.clear();
                motivo = "cancelado";
                break;
            };
            (estado, logits) = (e, l);
        }
        s.chaves.push(u64::from(id));
        forward_ms = ms(tf.elapsed());
    }
    for pedaco in fluxo.terminar() {
        p.saida.delta(ex::Delta {
            pedido_id: p.id.clone(),
            sessao_id: if s.avulsa { String::new() } else { s.id.clone() },
            texto: pedaco.texto,
            pensamento: pedaco.pensamento,
            indice: indice_delta,
        });
        indice_delta += 1;
    }
    let d_decode = t_decode.elapsed();
    let flops_decode = medidor.leitura().1 + medidor_cpu.leitura().1;

    // 5) chamadas de ferramenta
    // todas as chamadas de cada captura (o Ministral põe várias numa só), mais as achadas no texto (Llama 3)
    let chamadas: Vec<ex::ChamadaFerramenta> = fluxo
        .chamadas_brutas
        .iter()
        .flat_map(|bruta| crate::ferramentas::interpretar_todas(bruta, &oferecidas))
        .chain(fluxo.chamadas_texto.iter().cloned())
        .enumerate()
        .map(|(i, (nome, args))| ex::ChamadaFerramenta {
            pedido_id: p.id.clone(),
            sessao_id: if s.avulsa { String::new() } else { s.id.clone() },
            chamada_id: format!("{}-{}", p.id, i + 1),
            nome,
            argumentos_json: args,
        })
        .collect();
    if !chamadas.is_empty() && motivo == "fim" {
        motivo = "ferramenta";
    }
    // as internas o motor executa (instancia.rs); só as do cliente vão para ele
    let (chamadas_internas, chamadas_cliente): (Vec<ex::ChamadaFerramenta>, Vec<ex::ChamadaFerramenta>) =
        chamadas.iter().cloned().partition(|c| s.internas_ativas.contains(&c.nome.as_str()) && !s.ferramentas.iter().any(|f| f.nome == c.nome));
    for c in &chamadas_cliente {
        p.saida.chamada(c.clone());
    }

    // 6) a sessão guarda a resposta (a cancelada não entra no histórico; o KV fica para o prefixo)
    let resposta = fluxo.resposta.trim().to_string();
    let pensamento = fluxo.pensamento.trim().to_string();
    if motivo != "cancelado" {
        let mut msg = Mensagem::texto("assistant", resposta.clone());
        msg.pensamento = pensamento.clone();
        msg.chamadas = chamadas.clone();
        s.mensagens.push(msg);
    }
    s.estado = Some(estado);
    s.ultimo_uso = Instant::now();

    let n = f64::from(gerados);
    let metricas = ex::Metricas {
        tokens_prompt: prompt.ids.len() as u32,
        tokens_reusados: comum as u32,
        tokens_processados: novos.len() as u32,
        tokens_gerados: gerados,
        espera_fila_ms: ms(espera_fila),
        ttft_ms: ttft.map(ms).unwrap_or(0.0),
        prefill_ms: ms(d_prefill),
        decode_ms: ms(d_decode),
        prefill_tok_s: novos.len() as f64 / d_prefill.as_secs_f64().max(1e-9),
        decode_tok_s: if n > 0.0 { n / d_decode.as_secs_f64().max(1e-9) } else { 0.0 },
        dispositivo: if na_ram { "cpu".into() } else { ctx.dispositivo.clone() },
        // a mesma `chegada` vale para todas as rodadas das ferramentas internas: na última, cobre o pedido inteiro
        total_ms: ms(p.chegada.elapsed()),
        provedor: String::new(),
        custo_usd: 0.0,
        online: None,
    };
    if em.ativo {
        em.emitir(v1::evento::Tipo::Fim(v1::Fim {
            texto: if pensamento.is_empty() { resposta.clone() } else { format!("<think>{pensamento}</think>{resposta}") },
            pensamento: pensamento.clone(),
            resposta: resposta.clone(),
            tokens_prompt: prompt.ids.len() as u32,
            tokens_gerados: gerados,
            prefill_ms: metricas.prefill_ms,
            decode_ms: metricas.decode_ms,
            ttft_ms: metricas.ttft_ms,
            prefill_tok_s: metricas.prefill_tok_s,
            decode_tok_s: metricas.decode_tok_s,
            gflops_prefill: flops_prefill as f64 / 1e9 / d_prefill.as_secs_f64().max(1e-9),
            gflops_decode: if n > 0.0 { flops_decode as f64 / 1e9 / d_decode.as_secs_f64().max(1e-9) } else { 0.0 },
            motivo: motivo.into(),
        }));
    }
    let _ = indice_delta;
    Ok(Resultado {
        fim: ex::Fim {
            pedido_id: p.id.clone(),
            sessao_id: if s.avulsa { String::new() } else { s.id.clone() },
            motivo: motivo.into(),
            texto: resposta,
            pensamento,
            chamadas: chamadas_cliente,
            metricas: Some(metricas),
            usos: Vec::new(),
        },
        chamadas_internas,
        na_ram,
    })
}

/// O KV da sessão alinhado com o prompt (`chaves`): corta no maior prefixo comum (atenção), volta ao
/// instantâneo (recorrentes) ou recomeça do zero. Devolve o estado e quantas posições do prompt já estão nele.
pub(crate) fn alinhar(ctx: &Contexto, s: &mut Sessao, chaves: &[u64]) -> (Estado, usize) {
    let m = ctx.modelo.as_ref();
    let mut estado = s.estado.take().unwrap_or_else(|| m.novo_estado());
    if estado.posicao != s.chaves.len() {
        estado = m.novo_estado();
        s.chaves.clear();
        s.instantaneo = None;
    }
    let mut comum = prefixo_comum(chaves, &s.chaves);
    if comum == chaves.len() && comum > 0 {
        comum -= 1; // precisa dos logits do último token do prompt
    }
    if comum < s.chaves.len() && !estado.truncar(comum) {
        match &s.instantaneo {
            Some((pos, copia)) if *pos <= comum => {
                estado = copia.clonar().unwrap_or_else(|| m.novo_estado());
                comum = if estado.posicao == *pos { *pos } else { 0 };
            }
            _ => {
                estado = m.novo_estado();
                comum = 0;
            }
        }
    }
    if s.instantaneo.as_ref().is_some_and(|(pos, _)| *pos > comum) {
        s.instantaneo = None;
    }
    s.chaves.truncate(comum);
    (estado, comum)
}

/// Onde termina o histórico no prompt (antes do começo da fala do assistente): o ponto que o próximo turno
/// certamente repete.
fn fim_do_historico(ctx: &Contexto, s: &Sessao, pensar: bool, prompt: &crate::sessao::Prompt) -> Option<usize> {
    let h = montar_prompt(ctx, &s.system_efetivo(), &s.mensagens, &s.oferecidas(), pensar, false).ok()?;
    Some(recuar_ao_especial(ctx, &prompt.ids, prefixo_comum(&h.chaves, &prompt.chaves)))
}

/// Recua `n` até logo depois do último token especial de `ids[..n]`. Um token especial (`<|im_start|>`,
/// `<|turn>`…) nunca se funde com o vizinho, então o corte ali vale para qualquer texto que venha depois.
fn recuar_ao_especial(ctx: &Contexto, ids: &[u32], n: usize) -> usize {
    ids[..n.min(ids.len())].iter().rposition(|i| ctx.especiais.contains(i)).map(|p| p + 1).unwrap_or(0)
}

/// O que dá para processar antes de saber a próxima pergunta: o prefixo comum de dois prompts que só diferem
/// numa mensagem-teste do usuário no fim (o template pode exigir uma mensagem do usuário).
fn prefixo_estavel(ctx: &Contexto, s: &Sessao, pensar: bool) -> anyhow::Result<crate::sessao::Prompt> {
    let sonda = |t: &str| {
        let mut m = s.mensagens.clone();
        m.push(Mensagem::texto("user", t));
        montar_prompt(ctx, &s.system_efetivo(), &m, &s.oferecidas(), pensar, false)
    };
    // as sondas diferem já no 1º caractere; e o corte recua até o último token especial
    let (mut a, b) = (sonda("A")?, sonda("Z")?);
    let n = recuar_ao_especial(ctx, &a.ids, prefixo_comum(&a.chaves, &b.chaves));
    a.ids.truncate(n);
    a.chaves.truncate(n);
    a.midias.retain(|(ini, k, _)| ini + k <= n);
    Ok(a)
}

/// Só processa o que a sessão tem (system, mensagens novas, quadros), sem gerar: o próximo `Gerar` começa
/// com o KV pronto. Devolve quantos tokens passaram pelo modelo.
pub fn processar(ctx: &Contexto, s: &mut Sessao, cancelado: &AtomicBool) -> Result<usize, Falha> {
    let pensar = s.parametros.pensar.unwrap_or(false);
    let prompt = prefixo_estavel(ctx, s, pensar).map_err(|e| Falha::nova(ex::CodigoErro::PedidoInvalido, format!("{e:#}")))?;
    if prompt.ids.is_empty() {
        return Ok(0);
    }
    crate::multimodal::preparar_midias(ctx, &prompt)?;
    let (mut estado, comum) = alinhar(ctx, s, &prompt.chaves);
    let medidor = Medidor::novo(ctx.calc.as_ref());
    let mut ini = comum;
    while ini < prompt.ids.len() {
        if cancelado.load(Ordering::Relaxed) {
            break;
        }
        let fim = (ini + BLOCO_PREFILL).min(prompt.ids.len());
        crate::multimodal::alimentar_faixa(ctx, &medidor, &prompt, ini, fim, &mut estado);
        s.chaves.extend_from_slice(&prompt.chaves[ini..fim]);
        ini = fim;
    }
    if !estado.truncavel()
        && ini > comum
        && let Some(copia) = estado.clonar()
    {
        s.instantaneo = Some((ini, copia));
    }
    s.estado = Some(estado);
    s.ultimo_uso = Instant::now();
    Ok(ini - comum)
}

#[allow(clippy::too_many_arguments)]
fn emitir_token(
    ctx: &Contexto,
    em: &mut Emissor,
    logits: &[f32],
    id: u32,
    prob_amostragem: f32,
    passo: u32,
    estado: &Estado,
    fluxo: &Fluxo,
    candidatos: usize,
    forward_ms: f64,
    d_amostra: Duration,
) {
    let texto = ctx.texto_token(id);
    if !em.depuracao {
        em.emitir(v1::evento::Tipo::Token(v1::Token {
            passo,
            posicao: estado.posicao as u32,
            id,
            texto,
            pensamento: fluxo.pensando,
            forward_ms,
            amostragem_ms: ms(d_amostra),
            bytes_estado: estado.bytes() as u64,
            prob_amostragem,
            ..Default::default()
        }));
        return;
    }
    let crus = softmax(logits);
    let rank = logits.iter().filter(|&&l| l > logits[id as usize]).count() as u32;
    let entropia = -crus.iter().filter(|&&q| q > 0.0).map(|&q| q * q.log2()).sum::<f32>();
    let mut top: Vec<usize> = (0..crus.len()).collect();
    let k = candidatos.min(top.len()).max(1);
    top.select_nth_unstable_by(k - 1, |a, b| crus[*b].total_cmp(&crus[*a]));
    top.truncate(k);
    top.sort_by(|a, b| crus[*b].total_cmp(&crus[*a]));
    em.emitir(v1::evento::Tipo::Token(v1::Token {
        passo,
        posicao: estado.posicao as u32,
        id,
        texto,
        prob: crus[id as usize],
        prob_amostragem,
        rank,
        entropia,
        pensamento: fluxo.pensando,
        candidatos: top.iter().map(|&i| v1::Candidato { id: i as u32, texto: ctx.texto_token(i as u32), prob: crus[i], logit: logits[i] }).collect(),
        forward_ms,
        amostragem_ms: ms(d_amostra),
        bytes_estado: estado.bytes() as u64,
    }));
}

/// O mesmo prefill na CPU f32 (referência) e em `alvo` (formato simulado, ou a GPU), camada a camada.
fn comparar_precisao(m: &dyn ModeloLLM, ids: &[u32], alvo: &dyn Calculo, nome: &str, tipos: &[String], em: &mut Emissor) {
    let rodar = |calc: &dyn Calculo| {
        let mut obs = ObsEventos { em: None, fase: "", passo: 0, tipos, guardar: Some(Vec::new()) };
        let mut est: Estado = m.novo_estado();
        let t = Instant::now();
        let l = m.forward(calc, ids, &mut est, Some(&mut obs));
        (obs.guardar.unwrap_or_default(), l, t.elapsed())
    };
    let (ref_camadas, ref_logits, d_ref) = rodar(&Cpu);
    let (modo_camadas, modo_logits, d_modo) = rodar(alvo);
    let camadas: Vec<v1::PrecisaoCamada> = ref_camadas
        .iter()
        .zip(&modo_camadas)
        .enumerate()
        .map(|(i, (a, b))| v1::PrecisaoCamada {
            indice: i as u32,
            tipo: if i == 0 { "embedding".into() } else { tipos[i - 1].clone() },
            erro_relativo: erro_rel(b, a),
            cosseno: cosseno(a, b),
        })
        .collect();
    let (pa, pb) = (softmax(&ref_logits), softmax(&modo_logits));
    let kl: f32 = pa.iter().zip(&pb).filter(|(x, _)| **x > 0.0).map(|(x, y)| x * (x / y.max(1e-30)).log2()).sum::<f32>().max(0.0);
    let top5 = |l: &[f32]| {
        let mut i: Vec<usize> = (0..l.len()).collect();
        i.select_nth_unstable_by(4, |a, b| l[*b].total_cmp(&l[*a]));
        i.truncate(5);
        i
    };
    let (ta, tb) = (top5(&ref_logits), top5(&modo_logits));
    let pior = camadas.iter().map(|c| c.erro_relativo).fold(0.0f32, f32::max);
    em.emitir(v1::evento::Tipo::Precisao(v1::Precisao {
        modo: nome.into(),
        camadas,
        erro_logits: erro_rel(&modo_logits, &ref_logits),
        kl,
        top1_igual: motor::ops::argmax(&ref_logits) == motor::ops::argmax(&modo_logits),
        top5_comuns: ta.iter().filter(|x| tb.contains(x)).count() as u32,
        ms_f32: ms(d_ref),
        ms_modo: ms(d_modo),
    }));
    em.etapa(
        "precisao",
        &format!("f32 × {nome}"),
        format!("pior camada {pior:.2e} · KL {kl:.2e} bits · f32 {:.0} ms · {nome} {:.0} ms", ms(d_ref), ms(d_modo)),
        d_ref + d_modo,
    );
}

pub fn softmax(l: &[f32]) -> Vec<f32> {
    let max = l.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let e: Vec<f32> = l.iter().map(|v| (v - max).exp()).collect();
    let s: f32 = e.iter().sum();
    e.into_iter().map(|v| v / s).collect()
}

fn erro_rel(a: &[f32], b: &[f32]) -> f32 {
    let d: f32 = a.iter().zip(b).map(|(x, y)| (x - y) * (x - y)).sum::<f32>().sqrt();
    d / b.iter().map(|y| y * y).sum::<f32>().sqrt().max(1e-12)
}

fn cosseno(a: &[f32], b: &[f32]) -> f32 {
    let (ab, aa, bb) = a.iter().zip(b).fold((0.0f32, 0.0f32, 0.0f32), |(ab, aa, bb), (x, y)| (ab + x * y, aa + x * x, bb + y * y));
    ab / (aa.sqrt() * bb.sqrt()).max(1e-12)
}

/// Gerador pseudoaleatório xorshift64* — reprodutível pela semente.
pub struct Rng(u64);
impl Rng {
    pub fn novo(semente: u64) -> Self {
        Self(semente.max(1))
    }
    fn uniforme(&mut self) -> f32 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        ((self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 40) as f32) / (1u64 << 24) as f32
    }
}

thread_local! {
    /// os candidatos de um sorteio (peso, token), reaproveitados entre tokens (o vocabulário tem 262 mil)
    static CANDIDATOS: std::cell::RefCell<Vec<(f32, u32)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Peso abaixo disso (relativo ao do token mais provável) não entra na lista de candidatos: fica na "cauda",
/// que só é percorrida de novo se o sorteio cair nela (probabilidade ≤ 262 mil × 1e-9 ≈ 3e-4).
const LIMIAR_CAUDA: f32 = 1e-9;

/// Sorteia o próximo token: softmax com temperatura, top-k e top-p — exato, sem ordenar o vocabulário: uma
/// passada calcula os pesos e separa os candidatos; só a cabeça (os k maiores, ou os 1024 maiores) é
/// ordenada. Devolve (token, probabilidade dele na distribuição sorteada).
pub fn amostrar(logits: &[f32], temperatura: f32, top_k: usize, top_p: f32, rng: &mut Rng) -> (u32, f32) {
    if temperatura <= 0.0 {
        return (motor::ops::argmax(logits) as u32, 1.0);
    }
    let max = logits.iter().copied().filter(|x| x.is_finite()).fold(f32::NEG_INFINITY, f32::max);
    if !max.is_finite() {
        return (motor::ops::argmax(logits) as u32, 1.0);
    }
    let inv_t = 1.0 / temperatura;
    let peso = |l: f32| if l.is_finite() { ((l - max) * inv_t).exp() } else { 0.0 };
    CANDIDATOS.with_borrow_mut(|c| {
        c.clear();
        let mut total = 0.0f64;
        for (i, &l) in logits.iter().enumerate() {
            let w = peso(l);
            total += f64::from(w);
            if w >= LIMIAR_CAUDA {
                c.push((w, i as u32));
            }
        }
        let decrescente = |a: &(f32, u32), b: &(f32, u32)| b.0.total_cmp(&a.0);
        let k = if top_k > 0 { top_k.min(c.len()) } else { c.len().min(1024) };
        if k < c.len() {
            c.select_nth_unstable_by(k - 1, decrescente);
        }
        c[..k].sort_unstable_by(decrescente);
        if top_k > 0 {
            c.truncate(k);
            total = c.iter().map(|x| f64::from(x.0)).sum();
        }
        let sortear = |lista: &[(f32, u32)], massa: f64, u: f64| -> Option<(u32, f32)> {
            let mut acc = 0.0;
            lista
                .iter()
                .find(|x| {
                    acc += f64::from(x.0);
                    u < acc
                })
                .map(|x| (x.1, (f64::from(x.0) / massa) as f32))
        };
        if top_p > 0.0 && top_p < 1.0 {
            let alvo = f64::from(top_p) * total;
            let massa_cabeca: f64 = c[..k].iter().map(|x| f64::from(x.0)).sum();
            if alvo > massa_cabeca {
                // raro (distribuição achatada): o top-p passa da cabeça; ordena todos os candidatos
                c.sort_unstable_by(decrescente);
            }
            let (mut acc, mut corte) = (0.0, c.len());
            for (j, x) in c.iter().enumerate() {
                acc += f64::from(x.0);
                if acc >= alvo {
                    corte = j + 1;
                    break;
                }
            }
            let massa: f64 = c[..corte].iter().map(|x| f64::from(x.0)).sum();
            let u = f64::from(rng.uniforme()) * massa;
            return sortear(&c[..corte], massa, u).unwrap_or((c[corte - 1].1, (f64::from(c[corte - 1].0) / massa) as f32));
        }
        // sem top-p: a distribuição inteira — os candidatos (a ordem não importa para o sorteio) e, raramente,
        // a cauda
        let u = f64::from(rng.uniforme()) * total;
        if let Some(r) = sortear(c, total, u) {
            return r;
        }
        if top_k == 0 {
            let mut acc: f64 = c.iter().map(|x| f64::from(x.0)).sum();
            for (i, &l) in logits.iter().enumerate() {
                let w = peso(l);
                if w > 0.0 && w < LIMIAR_CAUDA {
                    acc += f64::from(w);
                    if u < acc {
                        return (i as u32, (f64::from(w) / total) as f32);
                    }
                }
            }
        }
        (c[0].1, (f64::from(c[0].0) / total) as f32)
    })
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn amostragem_gulosa_e_reprodutivel() {
        let l = vec![0.1, 2.0, -1.0, f32::NEG_INFINITY];
        assert_eq!(amostrar(&l, 0.0, 0, 0.0, &mut Rng::novo(1)).0, 1);
        let a: Vec<u32> = (0..20).map(|i| amostrar(&l, 0.8, 0, 0.9, &mut Rng::novo(i + 1)).0).collect();
        let b: Vec<u32> = (0..20).map(|i| amostrar(&l, 0.8, 0, 0.9, &mut Rng::novo(i + 1)).0).collect();
        assert_eq!(a, b);
        assert!(a.iter().all(|&i| i != 3), "token proibido nunca sai");
    }

    /// A frequência de cada token bate com o softmax exato, com e sem top-p, num vocabulário maior que a
    /// cabeça ordenada (a cauda tem massa e precisa sair).
    #[test]
    fn amostragem_segue_a_distribuicao() {
        let n = 3000;
        let l: Vec<f32> = (0..n).map(|i| if i < 3 { 2.0 - i as f32 * 0.5 } else { -1.0 }).collect();
        let max = 2.0f64;
        let w: Vec<f64> = l.iter().map(|&x| (f64::from(x) - max).exp()).collect();
        let total: f64 = w.iter().sum();
        let mut rng = Rng::novo(7);
        let mut cont = vec![0u32; n];
        let rodadas = 100_000;
        for _ in 0..rodadas {
            cont[amostrar(&l, 1.0, 0, 0.0, &mut rng).0 as usize] += 1;
        }
        let cauda_esperada: f64 = w[3..].iter().sum::<f64>() / total;
        let cauda_vista = f64::from(cont[3..].iter().sum::<u32>()) / f64::from(rodadas);
        let p0 = f64::from(cont[0]) / f64::from(rodadas);
        assert!((p0 - w[0] / total).abs() < 0.01, "p(0) {p0} × {}", w[0] / total);
        assert!((cauda_vista - cauda_esperada).abs() < 0.01, "cauda {cauda_vista} × {cauda_esperada}");
        // top-p menor que a probabilidade do primeiro (0,66% aqui): só ele
        let mut cont = vec![0u32; n];
        for _ in 0..20_000 {
            cont[amostrar(&l, 1.0, 0, 0.005, &mut rng).0 as usize] += 1;
        }
        assert_eq!(cont[0], 20_000, "top-p pequeno: só o mais provável");
        // top-p que passa da cabeça de 1024 (distribuição achatada)
        let plano = vec![0.0f32; n];
        let mut vistos = std::collections::HashSet::new();
        for _ in 0..20_000 {
            vistos.insert(amostrar(&plano, 1.0, 0, 0.9, &mut rng).0);
        }
        assert!(vistos.len() > 1100, "top-p 0.9 de 3000 iguais alcança além da cabeça ({} vistos)", vistos.len());
    }

    #[test]
    fn parametros_do_pedido_vencem_os_da_sessao() {
        let sessao = ex::Parametros { temperatura: Some(0.7), max_tokens: Some(100), ..Default::default() };
        let pedido = ex::Parametros { temperatura: Some(0.0), ..Default::default() };
        let r = resolver(&pedido, &sessao, NivelDetalhe::Nenhum);
        assert_eq!(r.temperatura, 0.0);
        assert_eq!(r.max_tokens, 100);
        assert_eq!(r.detalhe, NivelDetalhe::Nenhum);
    }
}
