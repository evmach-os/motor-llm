//! O pedido e o fluxo de cada família de API.
//!
//! - **Anthropic** (`POST /v1/messages`, `anthropic-version: 2026-10-21`): blocos de conteúdo; ferramentas como
//!   `tool_use`/`tool_result`; JSON por `output_config.format`; raciocínio adaptativo com `output_config.effort`; os
//!   blocos de raciocínio voltam intactos (com a assinatura) nos turnos seguintes; cache de prompt automático.
//! - **Compatível com OpenAI** (`POST /chat/completions`): `messages` com `image_url` (data URL), `tools`,
//!   `response_format`, `stream_options.include_usage`, e o raciocínio no campo que cada um usa
//!   (`reasoning_content`, `reasoning` ou `<think>` no texto).

use super::provedores::{Familia, Json, Provedor, Raciocinio};
use crate::multimodal::Midia;
use crate::sessao::{Mensagem, ParteSessao};
use base64::Engine;
use protocolo::externo as ex;
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

/// A versão da Messages API que o motor fala.
pub const VERSAO_ANTHROPIC: &str = "2026-10-21";

/// O que o pedido quer, já resolvido (pedido → sessão → padrão).
pub struct Opcoes<'a> {
    pub system: String,
    pub max_tokens: u32,
    pub pensar: bool,
    /// só quando o pedido (ou a sessão) disse; o padrão do motor (0, guloso) não é mandado
    pub temperatura: Option<f32>,
    pub top_p: Option<f32>,
    pub parar: &'a [String],
    pub esquema: Option<Value>,
    pub ferramentas: &'a [ex::Ferramenta],
}

pub fn url(p: &Provedor, base: &str) -> String {
    match p.familia {
        Familia::Anthropic => format!("{base}/messages"),
        Familia::OpenAi => format!("{base}/chat/completions"),
    }
}

/// A regra de JSON no system, para quem não garante o esquema pelo pedido.
fn regra_json(esquema: &Value) -> String {
    format!("Responda SOMENTE com um JSON válido (sem texto antes ou depois, sem ```), que siga este JSON Schema:\n{esquema}")
}

pub fn corpo(p: &Provedor, modelo: &str, mensagens: &[Mensagem], o: &Opcoes) -> Value {
    match p.familia {
        Familia::Anthropic => corpo_anthropic(p, modelo, mensagens, o),
        Familia::OpenAi => corpo_openai(p, modelo, mensagens, o),
    }
}

// ─── imagens ─────────────────────────────────────────────────────────────────────────────────────

/// O lado maior da imagem enviada, pelo orçamento de tokens do pedido (mais orçamento = mais detalhe).
fn lado_maximo(orcamento: u32) -> u32 {
    match orcamento {
        0..=70 => 448,
        71..=140 => 640,
        141..=280 => 896,
        281..=560 => 1152,
        _ => 1568,
    }
}

/// A imagem como JPEG em base64, reduzida pelo orçamento. Guardada por hash: o histórico vai inteiro a cada
/// pedido e a mesma imagem não é recodificada.
pub fn imagem_base64(m: &Midia) -> Arc<String> {
    static CACHE: OnceLock<Mutex<HashMap<u64, Arc<String>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(v) = cache.lock().unwrap().get(&m.hash) {
        return v.clone();
    }
    let lado = lado_maximo(m.orcamento_tokens);
    let mut img = image::RgbImage::from_raw(m.largura, m.altura, m.rgb.clone()).unwrap_or_else(|| image::RgbImage::new(1, 1));
    let maior = m.largura.max(m.altura);
    if maior > lado {
        let f = lado as f64 / maior as f64;
        let (w, h) = (((m.largura as f64 * f).round() as u32).max(1), ((m.altura as f64 * f).round() as u32).max(1));
        img = image::imageops::resize(&img, w, h, image::imageops::FilterType::Triangle);
    }
    let mut buf = Vec::new();
    let _ = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, 88).encode_image(&img);
    let v = Arc::new(base64::engine::general_purpose::STANDARD.encode(&buf));
    let mut c = cache.lock().unwrap();
    if c.len() > 128 {
        c.clear();
    }
    c.insert(m.hash, v.clone());
    v
}

// ─── Anthropic ───────────────────────────────────────────────────────────────────────────────────

fn blocos_usuario_anthropic(m: &Mensagem) -> Vec<Value> {
    let mut v = Vec::new();
    for parte in &m.partes {
        match parte {
            ParteSessao::Texto(t) if !t.is_empty() => v.push(json!({ "type": "text", "text": t })),
            ParteSessao::Texto(_) => {}
            ParteSessao::Imagem(i) => {
                v.push(json!({ "type": "image", "source": { "type": "base64", "media_type": "image/jpeg", "data": *imagem_base64(i) } }))
            }
            ParteSessao::Quadro { midia, t_ms } => {
                v.push(json!({ "type": "text", "text": format!("[quadro {}]", crate::multimodal::instante(*t_ms)) }));
                v.push(
                    json!({ "type": "image", "source": { "type": "base64", "media_type": "image/jpeg", "data": *imagem_base64(midia) } }),
                );
            }
        }
    }
    v
}

fn args_json(a: &str) -> Value {
    match serde_json::from_str::<Value>(a) {
        Ok(v @ Value::Object(_)) => v,
        _ => json!({}),
    }
}

fn mensagens_anthropic(mensagens: &[Mensagem]) -> Vec<Value> {
    let mut saida: Vec<(String, Vec<Value>)> = Vec::new();
    for m in mensagens {
        let (papel, blocos) = match m.papel.as_str() {
            "assistant" => {
                let blocos = match m.bruto.as_ref().and_then(|b| b.get("anthropic")).and_then(|b| b.as_array()) {
                    Some(b) => b.clone(),
                    None => {
                        let mut b = Vec::new();
                        let t = m.texto_plano();
                        if !t.is_empty() {
                            b.push(json!({ "type": "text", "text": t }));
                        }
                        for c in &m.chamadas {
                            b.push(
                                json!({ "type": "tool_use", "id": c.chamada_id, "name": c.nome, "input": args_json(&c.argumentos_json) }),
                            );
                        }
                        b
                    }
                };
                ("assistant", blocos)
            }
            "tool" => ("user", vec![json!({ "type": "tool_result", "tool_use_id": m.chamada_id, "content": m.texto_plano() })]),
            // system no meio da conversa: vira um aviso do usuário (vale em todos os modelos)
            "system" => ("user", vec![json!({ "type": "text", "text": format!("[sistema] {}", m.texto_plano()) })]),
            _ => ("user", blocos_usuario_anthropic(m)),
        };
        if blocos.is_empty() {
            continue;
        }
        match saida.last_mut() {
            Some((p, b)) if p == papel => b.extend(blocos),
            _ => saida.push((papel.to_string(), blocos)),
        }
    }
    if saida.first().is_some_and(|(p, _)| p == "assistant") {
        saida.insert(0, ("user".into(), vec![json!({ "type": "text", "text": "(continue)" })]));
    }
    saida.into_iter().map(|(p, b)| json!({ "role": p, "content": b })).collect()
}

fn corpo_anthropic(p: &Provedor, modelo: &str, mensagens: &[Mensagem], o: &Opcoes) -> Value {
    let reserva = if o.pensar { p.reserva.1 } else { p.reserva.0 };
    let mut c = Map::new();
    c.insert("model".into(), json!(modelo));
    c.insert("max_tokens".into(), json!(o.max_tokens + reserva));
    c.insert("stream".into(), json!(true));
    // cache de prompt automático: o histórico de uma sessão é relido mais barato no turno seguinte
    c.insert("cache_control".into(), json!({ "type": "ephemeral" }));
    if !o.system.trim().is_empty() {
        c.insert("system".into(), json!(o.system));
    }
    c.insert("messages".into(), Value::Array(mensagens_anthropic(mensagens)));
    if !o.ferramentas.is_empty() {
        let tools: Vec<Value> = o
            .ferramentas
            .iter()
            .map(|f| json!({ "name": f.nome, "description": f.descricao, "input_schema": serde_json::from_str::<Value>(&f.parametros_json).unwrap_or(json!({ "type": "object", "properties": {} })) }))
            .collect();
        c.insert("tools".into(), Value::Array(tools));
    }
    let mut saida = Map::new();
    if let Some(e) = &o.esquema {
        saida.insert("format".into(), json!({ "type": "json_schema", "schema": e }));
    }
    if Provedor::anthropic_atual(modelo) {
        // os Claude atuais pensam sempre um pouco; "pensar" mostra o resumo do raciocínio e pede mais esforço
        let mut pensar = json!({ "type": "adaptive" });
        if o.pensar {
            pensar["display"] = json!("summarized");
        }
        let descarta = p.descarta_raciocinio(modelo);
        if descarta {
            pensar["block_binding"] = json!({ "prefix_mismatch_behavior": "drop_block" });
        }
        if o.pensar || descarta {
            c.insert("thinking".into(), pensar);
        }
        saida.insert("effort".into(), json!(if o.pensar { "high" } else { "low" }));
    }
    if !saida.is_empty() {
        c.insert("output_config".into(), Value::Object(saida));
    }
    let parar: Vec<&String> = o.parar.iter().filter(|s| !s.trim().is_empty()).collect();
    if !parar.is_empty() {
        c.insert("stop_sequences".into(), json!(parar));
    }
    // temperature/top_p/top_k: a versão 2026-10-21 recusa em todos os modelos (não vão)
    Value::Object(c)
}

// ─── compatível com OpenAI ───────────────────────────────────────────────────────────────────────

fn conteudo_usuario_openai(m: &Mensagem) -> Value {
    if !m.tem_midia() {
        return json!(m.texto_plano());
    }
    let mut v = Vec::new();
    for parte in &m.partes {
        match parte {
            ParteSessao::Texto(t) if !t.is_empty() => v.push(json!({ "type": "text", "text": t })),
            ParteSessao::Texto(_) => {}
            ParteSessao::Imagem(i) => {
                v.push(json!({ "type": "image_url", "image_url": { "url": format!("data:image/jpeg;base64,{}", imagem_base64(i)) } }))
            }
            ParteSessao::Quadro { midia, t_ms } => {
                v.push(json!({ "type": "text", "text": format!("[quadro {}]", crate::multimodal::instante(*t_ms)) }));
                v.push(json!({ "type": "image_url", "image_url": { "url": format!("data:image/jpeg;base64,{}", imagem_base64(midia)) } }));
            }
        }
    }
    Value::Array(v)
}

fn mensagens_openai(system: &str, mensagens: &[Mensagem]) -> Vec<Value> {
    let mut v = Vec::new();
    if !system.trim().is_empty() {
        v.push(json!({ "role": "system", "content": system }));
    }
    for m in mensagens {
        match m.papel.as_str() {
            "assistant" => match m.bruto.as_ref().and_then(|b| b.get("openai")) {
                Some(b) => v.push(b.clone()),
                None => v.push(assistente_openai(&m.texto_plano(), "", &m.chamadas, false)),
            },
            "tool" => v.push(json!({ "role": "tool", "tool_call_id": m.chamada_id, "content": m.texto_plano() })),
            "system" => v.push(json!({ "role": "system", "content": m.texto_plano() })),
            _ => v.push(json!({ "role": "user", "content": conteudo_usuario_openai(m) })),
        }
    }
    v
}

/// A mensagem do assistente como o provedor espera de volta (com o raciocínio nos que pedem: DeepSeek, MiniMax e
/// Z.ai querem o `reasoning_content` de volta no meio de um ciclo de ferramentas).
pub fn assistente_openai(texto: &str, pensamento: &str, chamadas: &[ex::ChamadaFerramenta], com_raciocinio: bool) -> Value {
    let mut m = Map::new();
    m.insert("role".into(), json!("assistant"));
    m.insert("content".into(), if texto.is_empty() && !chamadas.is_empty() { Value::Null } else { json!(texto) });
    if com_raciocinio && !pensamento.is_empty() {
        m.insert("reasoning_content".into(), json!(pensamento));
    }
    if !chamadas.is_empty() {
        m.insert(
            "tool_calls".into(),
            Value::Array(chamadas.iter().map(|c| json!({ "id": c.chamada_id, "type": "function", "function": { "name": c.nome, "arguments": c.argumentos_json } })).collect()),
        );
    }
    Value::Object(m)
}

fn corpo_openai(p: &Provedor, modelo: &str, mensagens: &[Mensagem], o: &Opcoes) -> Value {
    let reserva = if o.pensar { p.reserva.1 } else { p.reserva.0 };
    let mut system = o.system.clone();
    if let Some(e) = &o.esquema
        && p.json != Json::Esquema
    {
        system = if system.trim().is_empty() { regra_json(e) } else { format!("{}\n\n{}", system.trim_end(), regra_json(e)) };
    }
    let mut c = Map::new();
    c.insert("model".into(), json!(modelo));
    c.insert("stream".into(), json!(true));
    c.insert("messages".into(), Value::Array(mensagens_openai(&system, mensagens)));
    c.insert(p.campo_max.into(), json!(o.max_tokens + reserva));
    if p.uso_no_fluxo {
        c.insert("stream_options".into(), json!({ "include_usage": true }));
    }
    if !o.ferramentas.is_empty() {
        let tools: Vec<Value> = o
            .ferramentas
            .iter()
            .map(|f| {
                json!({ "type": "function", "function": { "name": f.nome, "description": f.descricao,
                    "parameters": serde_json::from_str::<Value>(&f.parametros_json).unwrap_or(json!({ "type": "object", "properties": {} })) } })
            })
            .collect();
        c.insert("tools".into(), Value::Array(tools));
        if p.id == "zai" {
            c.insert("tool_stream".into(), json!(true)); // sem isto a Z.ai não manda as chamadas em fluxo
        }
    }
    if let Some(e) = &o.esquema {
        match p.json {
            Json::Esquema => {
                c.insert(
                    "response_format".into(),
                    json!({ "type": "json_schema", "json_schema": { "name": "resposta", "schema": e, "strict": false } }),
                );
            }
            Json::Objeto => {
                c.insert("response_format".into(), json!({ "type": "json_object" }));
            }
            Json::Instrucao => {}
        }
    }
    if p.amostragem {
        if let Some(t) = o.temperatura {
            c.insert("temperature".into(), json!(t));
        }
        if let Some(t) = o.top_p.filter(|t| *t > 0.0 && *t < 1.0) {
            c.insert("top_p".into(), json!(t));
        }
    }
    let parar: Vec<&String> = o.parar.iter().filter(|s| !s.trim().is_empty()).take(4).collect();
    if p.parar && !parar.is_empty() {
        c.insert("stop".into(), json!(parar));
    }
    match p.raciocinio {
        Raciocinio::Esforco => {
            // o Grok "non-reasoning" recusa o campo
            if !modelo.contains("non-reasoning") {
                c.insert("reasoning_effort".into(), json!(if o.pensar { "high" } else { "low" }));
            }
        }
        Raciocinio::Thinking => {
            c.insert("thinking".into(), json!({ "type": if o.pensar { "enabled" } else { "disabled" } }));
        }
        Raciocinio::ChatTemplate => {
            c.insert("chat_template_kwargs".into(), json!({ "enable_thinking": o.pensar }));
        }
        Raciocinio::OpenRouter => {
            c.insert("reasoning".into(), json!({ "enabled": o.pensar }));
        }
        Raciocinio::Fixo | Raciocinio::Anthropic => {}
    }
    Value::Object(c)
}

// ─── o fluxo ─────────────────────────────────────────────────────────────────────────────────────

/// A contagem que o provedor informou (cada campo pode vir em um pedaço diferente).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Uso {
    pub entrada: Option<u32>,
    pub saida: Option<u32>,
    /// lidos do cache de prompt do provedor (o "KV reaproveitado" do online)
    pub cache: Option<u32>,
    /// gravados no cache de prompt (a Anthropic cobra à parte)
    pub cache_escrita: Option<u32>,
    /// tokens de raciocínio, quando o provedor os separa (já estão dentro de `saida`)
    pub raciocinio: Option<u32>,
    /// US$ que o provedor informou (OpenRouter)
    pub custo: Option<f64>,
}

impl Uso {
    /// Fica com o que veio agora; o que não veio continua como estava.
    pub fn juntar(&mut self, u: Uso) {
        self.entrada = u.entrada.or(self.entrada);
        self.saida = u.saida.or(self.saida);
        self.cache = u.cache.or(self.cache);
        self.cache_escrita = u.cache_escrita.or(self.cache_escrita);
        self.raciocinio = u.raciocinio.or(self.raciocinio);
        self.custo = u.custo.or(self.custo);
    }
}

/// Um acontecimento do fluxo, igual para as duas famílias.
#[derive(Clone, Debug, PartialEq)]
pub enum Ev {
    Texto(String),
    Pensamento(String),
    /// um pedaço de chamada de ferramenta (o `indice` junta os pedaços; `id`/`nome` vêm no primeiro)
    Chamada {
        indice: usize,
        id: Option<String>,
        nome: Option<String>,
        args: String,
    },
    Uso(Uso),
    /// o modelo que respondeu e o id da resposta, como o provedor informou
    Origem {
        modelo: Option<String>,
        id: Option<String>,
    },
    /// fim | limite | parada | ferramenta | recusado
    Motivo(String),
    Fim,
    Erro(String),
}

/// Lê o fluxo de uma família e guarda o que precisa para devolver a mensagem do assistente intacta.
pub enum Leitor {
    Anthropic { blocos: Vec<Value>, json: HashMap<usize, String> },
    OpenAi { think: Think, ids: HashMap<usize, usize> },
}

impl Leitor {
    pub fn novo(f: Familia) -> Self {
        match f {
            Familia::Anthropic => Leitor::Anthropic { blocos: Vec::new(), json: HashMap::new() },
            Familia::OpenAi => Leitor::OpenAi { think: Think::default(), ids: HashMap::new() },
        }
    }

    /// Um evento SSE (nome, dado) → os acontecimentos.
    pub fn ler(&mut self, evento: &str, dado: &str) -> Vec<Ev> {
        match self {
            Leitor::Anthropic { blocos, json } => ler_anthropic(blocos, json, evento, dado),
            Leitor::OpenAi { think, ids } => ler_openai(think, ids, dado),
        }
    }

    /// O texto que ficou preso esperando para saber se era `<think>` (fim do fluxo).
    pub fn terminar(&mut self) -> Vec<Ev> {
        match self {
            Leitor::OpenAi { think, .. } => think.terminar(),
            Leitor::Anthropic { .. } => Vec::new(),
        }
    }

    /// Os blocos do assistente como vieram (Anthropic), para mandar de volta iguais no turno seguinte.
    pub fn blocos_anthropic(&self) -> Option<Value> {
        match self {
            Leitor::Anthropic { blocos, .. } => Some(Value::Array(blocos.clone())),
            Leitor::OpenAi { .. } => None,
        }
    }
}

fn motivo_anthropic(s: &str) -> &'static str {
    match s {
        "max_tokens" | "model_context_window_exceeded" => "limite",
        "stop_sequence" => "parada",
        "tool_use" => "ferramenta",
        "refusal" => "recusado",
        // o modelo não conseguiu seguir o esquema: o que veio não é a resposta
        "schema_enforcement_failed" => "esquema",
        _ => "fim",
    }
}

fn u32_de(v: &Value) -> Option<u32> {
    v.as_u64().map(|n| n as u32)
}

/// `model` e `id` da resposta (nas duas famílias têm o mesmo nome).
fn origem(v: &Value) -> Ev {
    let texto = |c: &Value| c.as_str().filter(|s| !s.is_empty()).map(String::from);
    Ev::Origem { modelo: texto(&v["model"]), id: texto(&v["id"]) }
}

fn ler_anthropic(blocos: &mut Vec<Value>, parciais: &mut HashMap<usize, String>, evento: &str, dado: &str) -> Vec<Ev> {
    let Ok(v) = serde_json::from_str::<Value>(dado) else { return Vec::new() };
    let tipo = if evento.is_empty() { v["type"].as_str().unwrap_or_default().to_string() } else { evento.to_string() };
    let mut ev = Vec::new();
    match tipo.as_str() {
        "message_start" => {
            let u = &v["message"]["usage"];
            let (cache, escrita) = (u32_de(&u["cache_read_input_tokens"]), u32_de(&u["cache_creation_input_tokens"]));
            // a Anthropic conta à parte o que veio do cache e o que entrou nele: a entrada é a soma dos três
            let entrada = u32_de(&u["input_tokens"]).map(|n| n + cache.unwrap_or(0) + escrita.unwrap_or(0));
            ev.push(origem(&v["message"]));
            ev.push(Ev::Uso(Uso { entrada, saida: u32_de(&u["output_tokens"]), cache, cache_escrita: escrita, ..Default::default() }));
        }
        "content_block_start" => {
            let i = v["index"].as_u64().unwrap_or(blocos.len() as u64) as usize;
            let b = v["content_block"].clone();
            if b["type"] == "tool_use" {
                ev.push(Ev::Chamada {
                    indice: i,
                    id: b["id"].as_str().map(String::from),
                    nome: b["name"].as_str().map(String::from),
                    args: String::new(),
                });
                parciais.insert(i, String::new());
            }
            while blocos.len() <= i {
                blocos.push(Value::Null);
            }
            blocos[i] = b;
        }
        "content_block_delta" => {
            let i = v["index"].as_u64().unwrap_or(0) as usize;
            let d = &v["delta"];
            let bloco = blocos.get_mut(i);
            match d["type"].as_str().unwrap_or_default() {
                "text_delta" => {
                    let t = d["text"].as_str().unwrap_or_default();
                    if let Some(b) = bloco {
                        b["text"] = json!(format!("{}{t}", b["text"].as_str().unwrap_or_default()));
                    }
                    ev.push(Ev::Texto(t.into()));
                }
                "thinking_delta" => {
                    let t = d["thinking"].as_str().unwrap_or_default();
                    if let Some(b) = bloco {
                        b["thinking"] = json!(format!("{}{t}", b["thinking"].as_str().unwrap_or_default()));
                    }
                    ev.push(Ev::Pensamento(t.into()));
                }
                "signature_delta" => {
                    if let Some(b) = bloco {
                        b["signature"] = json!(format!(
                            "{}{}",
                            b["signature"].as_str().unwrap_or_default(),
                            d["signature"].as_str().unwrap_or_default()
                        ));
                    }
                }
                "input_json_delta" => {
                    let t = d["partial_json"].as_str().unwrap_or_default();
                    parciais.entry(i).or_default().push_str(t);
                    ev.push(Ev::Chamada { indice: i, id: None, nome: None, args: t.into() });
                }
                _ => {}
            }
        }
        "content_block_stop" => {
            let i = v["index"].as_u64().unwrap_or(0) as usize;
            if let (Some(p), Some(b)) = (parciais.remove(&i), blocos.get_mut(i)) {
                b["input"] = args_json(if p.trim().is_empty() { "{}" } else { &p });
            }
        }
        "message_delta" => {
            if let Some(s) = v["delta"]["stop_reason"].as_str() {
                ev.push(Ev::Motivo(motivo_anthropic(s).into()));
            }
            let u = &v["usage"];
            if u.is_object() {
                ev.push(Ev::Uso(Uso { saida: u32_de(&u["output_tokens"]), ..Default::default() }));
            }
        }
        "message_stop" => ev.push(Ev::Fim),
        "error" => ev.push(Ev::Erro(format!(
            "{} ({})",
            v["error"]["message"].as_str().unwrap_or("erro no meio da resposta"),
            v["error"]["type"].as_str().unwrap_or("erro")
        ))),
        _ => {} // ping e tipos novos: ignorados
    }
    ev
}

fn motivo_openai(s: &str) -> &'static str {
    match s {
        "length" => "limite",
        "tool_calls" | "function_call" => "ferramenta",
        "content_filter" => "recusado",
        _ => "fim",
    }
}

fn ler_openai(think: &mut Think, ids: &mut HashMap<usize, usize>, dado: &str) -> Vec<Ev> {
    if dado.trim() == "[DONE]" {
        let mut ev = think.terminar();
        ev.push(Ev::Fim);
        return ev;
    }
    let Ok(v) = serde_json::from_str::<Value>(dado) else { return Vec::new() };
    let mut ev = Vec::new();
    if v["error"].is_object() {
        ev.push(Ev::Erro(v["error"]["message"].as_str().unwrap_or("erro no meio da resposta").to_string()));
        return ev;
    }
    if v["model"].is_string() || v["id"].is_string() {
        ev.push(origem(&v));
    }
    if let Some(ch) = v["choices"].get(0) {
        let d = &ch["delta"];
        for campo in ["reasoning_content", "reasoning"] {
            if let Some(t) = d[campo].as_str().filter(|t| !t.is_empty()) {
                ev.push(Ev::Pensamento(t.into()));
                break;
            }
        }
        if let Some(t) = d["content"].as_str().filter(|t| !t.is_empty()) {
            ev.extend(think.empurrar(t));
        }
        if let Some(chamadas) = d["tool_calls"].as_array() {
            for (pos, c) in chamadas.iter().enumerate() {
                // sem `index` (alguns compatíveis mandam a chamada inteira de uma vez): a posição na lista
                let bruto = c["index"].as_u64().map(|n| n as usize).unwrap_or(ids.len() + pos);
                let n = ids.len();
                let indice = *ids.entry(bruto).or_insert(n);
                ev.push(Ev::Chamada {
                    indice,
                    id: c["id"].as_str().filter(|s| !s.is_empty()).map(String::from),
                    nome: c["function"]["name"].as_str().filter(|s| !s.is_empty()).map(String::from),
                    args: c["function"]["arguments"].as_str().map(String::from).unwrap_or_else(|| {
                        // alguns mandam os argumentos já como objeto
                        let a = &c["function"]["arguments"];
                        if a.is_object() { a.to_string() } else { String::new() }
                    }),
                });
            }
        }
        if let Some(s) = ch["finish_reason"].as_str() {
            ev.push(Ev::Motivo(motivo_openai(s).into()));
        }
    }
    let u = &v["usage"];
    if u.is_object() {
        ev.push(Ev::Uso(Uso {
            entrada: u32_de(&u["prompt_tokens"]),
            saida: u32_de(&u["completion_tokens"]),
            cache: u32_de(&u["prompt_tokens_details"]["cached_tokens"]).or_else(|| u32_de(&u["prompt_cache_hit_tokens"])),
            cache_escrita: u32_de(&u["prompt_tokens_details"]["cache_write_tokens"]),
            raciocinio: u32_de(&u["completion_tokens_details"]["reasoning_tokens"]),
            custo: u["cost"].as_f64(),
        }));
    }
    ev
}

/// Separa o raciocínio que alguns modelos escrevem no próprio texto (`<think>…</think>` no começo).
#[derive(Default)]
pub struct Think {
    estado: u8, // 0 = começo (ainda não sabe), 1 = pensando, 2 = texto
    buf: String,
}

const ABRE: &str = "<think>";
const FECHA: &str = "</think>";

impl Think {
    pub fn empurrar(&mut self, t: &str) -> Vec<Ev> {
        let mut ev = Vec::new();
        self.buf.push_str(t);
        loop {
            match self.estado {
                0 => {
                    let s = self.buf.trim_start();
                    if let Some(resto) = s.strip_prefix(ABRE) {
                        self.buf = resto.to_string();
                        self.estado = 1;
                    } else if ABRE.starts_with(s) {
                        return ev; // pode ser o começo de <think>: espera mais
                    } else {
                        self.estado = 2;
                    }
                }
                1 => {
                    if let Some(i) = self.buf.find(FECHA) {
                        let pensado = self.buf[..i].to_string();
                        if !pensado.is_empty() {
                            ev.push(Ev::Pensamento(pensado));
                        }
                        self.buf = self.buf[i + FECHA.len()..].trim_start_matches(['\n', '\r']).to_string();
                        self.estado = 2;
                    } else {
                        // segura só o que pode ser o começo de </think>
                        let mut corte = self.buf.len().saturating_sub(FECHA.len() - 1);
                        while !self.buf.is_char_boundary(corte) {
                            corte -= 1;
                        }
                        if corte > 0 {
                            ev.push(Ev::Pensamento(self.buf[..corte].to_string()));
                            self.buf.drain(..corte);
                        }
                        return ev;
                    }
                }
                _ => {
                    if !self.buf.is_empty() {
                        ev.push(Ev::Texto(std::mem::take(&mut self.buf)));
                    }
                    return ev;
                }
            }
        }
    }

    pub fn terminar(&mut self) -> Vec<Ev> {
        let resto = std::mem::take(&mut self.buf);
        if resto.is_empty() {
            return Vec::new();
        }
        vec![if self.estado == 1 { Ev::Pensamento(resto) } else { Ev::Texto(resto) }]
    }
}
