//! API HTTP no formato da OpenAI (`/v1/models`, `/v1/chat/completions`), para o chat do VS Code e qualquer programa que fale
//! esse formato (Continue, Cline…). Só em 127.0.0.1 e, como o gRPC, sem chave: `Host` e `Origin` são conferidos, para uma
//! página aberta no navegador não conseguir usar o motor.
//!
//! As ferramentas do pedido são do cliente (ele as executa). A pesquisa na internet é a do motor (`busca_web`), quando
//! está ligada na configuração.

use crate::Nucleo;
use crate::saida::{Falha, Saida};
use axum::extract::{DefaultBodyLimit, Path, Request, State};
use axum::http::{StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::Engine;
use protocolo::externo as ex;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::convert::Infallible;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use tokio_util::sync::CancellationToken;

/// Uma conversa com muitas capturas de tela passa fácil dos 2 MB padrão do axum.
const MAX_CORPO: usize = 256 << 20;
/// Sem `max_tokens` no pedido (o VS Code não manda). O que não couber na janela sai daqui.
const MAX_RESPOSTA: u32 = 16_384;
/// Imagem sem `detail`: o texto de uma captura de tela precisa de mais que os 280 do padrão.
const ORCAMENTO_IMAGEM: u32 = 560;

#[derive(Clone)]
struct App {
    nucleo: Arc<Nucleo>,
    porta: u16,
}

/// O erro no formato da OpenAI.
struct Erro(StatusCode, String, &'static str);

impl IntoResponse for Erro {
    fn into_response(self) -> Response {
        (self.0, Json(corpo_erro(&self.1, self.2))).into_response()
    }
}

fn corpo_erro(mensagem: &str, codigo: &str) -> Value {
    json!({ "error": { "message": mensagem, "type": "motor_llm", "code": codigo } })
}

fn codigo_erro(c: ex::CodigoErro) -> (StatusCode, &'static str) {
    use ex::CodigoErro as C;
    match c {
        C::ModeloInexistente => (StatusCode::NOT_FOUND, "model_not_found"),
        C::ContextoExcedido => (StatusCode::BAD_REQUEST, "context_length_exceeded"),
        C::SemMemoria | C::ModeloIndisponivel => (StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
        C::ConsentimentoOnline => (StatusCode::FORBIDDEN, "consent_required"),
        C::ProvedorOnline => (StatusCode::BAD_GATEWAY, "provider_error"),
        C::Interno | C::Desconhecido => (StatusCode::INTERNAL_SERVER_ERROR, "internal_error"),
        _ => (StatusCode::BAD_REQUEST, "invalid_request_error"),
    }
}

impl From<Falha> for Erro {
    fn from(f: Falha) -> Self {
        let (s, c) = codigo_erro(f.codigo);
        Erro(s, f.mensagem, c)
    }
}

fn ruim(m: impl Into<String>) -> Erro {
    Erro(StatusCode::BAD_REQUEST, m.into(), "invalid_request_error")
}

async fn guarda(State(app): State<App>, req: Request, next: Next) -> Result<Response, Erro> {
    let nao = |m: &str| Err(Erro(StatusCode::FORBIDDEN, m.into(), "forbidden"));
    let host = req.headers().get(header::HOST).and_then(|h| h.to_str().ok()).unwrap_or_default();
    if ![format!("127.0.0.1:{}", app.porta), format!("localhost:{}", app.porta), format!("[::1]:{}", app.porta)].iter().any(|v| v == host) {
        return nao("use o endereço 127.0.0.1 desta máquina");
    }
    // programas não mandam `Origin`; as páginas da web mandam sempre
    if let Some(o) = req.headers().get(header::ORIGIN)
        && !o.to_str().is_ok_and(|o| o.starts_with("vscode-file://") || o.starts_with("vscode-webview://"))
    {
        return nao("páginas da web não podem usar o motor");
    }
    Ok(next.run(req).await)
}

// ─── modelos ─────────────────────────────────────────────────────────────────────────────────────

/// Os modelos que respondem agora, no formato da OpenAI, com o que a extensão do VS Code precisa saber.
fn listar(n: &Nucleo) -> Vec<Value> {
    let online = n.comp.online.aceito();
    let mut v: Vec<Value> = n
        .listar_modelos()
        .iter()
        .filter(|m| if m.online { online && m.situacao != ex::Situacao::Erro as i32 } else { m.bytes_disco > 0 })
        .filter(|m| m.capacidades.as_ref().is_some_and(|c| c.texto))
        .map(|m| {
            let c = m.capacidades.unwrap_or_default();
            let janela = if m.online { m.contexto_max } else { n.janela(&m.nome) };
            json!({
                "id": m.nome, "object": "model", "created": 0, "owned_by": if m.online { m.provedor.as_str() } else { "motor-llm" },
                "context_length": janela,
                "motor": {
                    "contexto_max": m.contexto_max, "janela": janela, "max_resposta": max_resposta(janela),
                    "ferramentas": c.ferramentas, "imagem": c.imagem, "pensamento": c.pensamento,
                    "padrao": m.padrao, "online": m.online, "dispositivo": m.dispositivo,
                },
            })
        })
        .collect();
    v.sort_by_key(|m| m["motor"]["padrao"] != json!(true));
    v
}

/// Os 10% da janela que ficam para a resposta e para a memória.
fn max_resposta(janela: u32) -> u32 {
    if janela == 0 { 4096 } else { (janela / 10).clamp(1024, MAX_RESPOSTA) }
}

async fn modelos(State(app): State<App>) -> Json<Value> {
    let lista = tokio::task::spawn_blocking(move || listar(&app.nucleo)).await.unwrap_or_default();
    Json(json!({ "object": "list", "data": lista }))
}

async fn modelo(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Value>, Erro> {
    let lista = tokio::task::spawn_blocking(move || listar(&app.nucleo)).await.unwrap_or_default();
    let achado = lista.into_iter().find(|m| m["id"] == id.as_str());
    achado.map(Json).ok_or_else(|| Erro(StatusCode::NOT_FOUND, format!("o motor não tem o modelo \"{id}\""), "model_not_found"))
}

// ─── contagem de tokens ──────────────────────────────────────────────────────────────────────────

#[derive(Deserialize)]
struct PedidoTokens {
    #[serde(default)]
    modelo: String,
    textos: Vec<String>,
}

type Tokenizadores = Mutex<HashMap<std::path::PathBuf, Arc<tokenizers::Tokenizer>>>;
static TOKENIZADORES: std::sync::LazyLock<Tokenizadores> = std::sync::LazyLock::new(Mutex::default);

/// Tokens de cada texto, com o tokenizador do próprio modelo (online: 4 caracteres por token).
async fn tokens(State(app): State<App>, Json(p): Json<PedidoTokens>) -> Result<Json<Value>, Erro> {
    let nome = app.nucleo.modelo_ou_padrao(&p.modelo);
    let contados = tokio::task::spawn_blocking(move || -> Result<Vec<usize>, String> {
        if crate::online::parece_online(&nome) {
            return Ok(p.textos.iter().map(|t| t.chars().count().div_ceil(4)).collect());
        }
        let arquivo = crate::cadastro::pasta_de_texto(&app.nucleo.pasta_modelos(), &nome).join("tokenizer.json");
        let guardado = TOKENIZADORES.lock().unwrap().get(&arquivo).cloned();
        let tok = match guardado {
            Some(t) => t,
            None => {
                let t = Arc::new(
                    tokenizers::Tokenizer::from_file(&arquivo)
                        .map_err(|e| format!("o modelo {nome} não tem um tokenizador que abra: {e}"))?,
                );
                TOKENIZADORES.lock().unwrap().insert(arquivo, t.clone());
                t
            }
        };
        p.textos.iter().map(|t| tok.encode(t.as_str(), false).map(|e| e.len()).map_err(|e| e.to_string())).collect()
    })
    .await
    .map_err(|e| ruim(e.to_string()))?
    .map_err(ruim)?;
    Ok(Json(json!({ "tokens": contados })))
}

// ─── do formato da OpenAI para o do motor ────────────────────────────────────────────────────────

#[derive(Deserialize)]
struct Pedido {
    #[serde(default)]
    model: String,
    messages: Vec<Value>,
    #[serde(default)]
    tools: Vec<Value>,
    #[serde(default)]
    tool_choice: Value,
    #[serde(default)]
    stream: bool,
    #[serde(default)]
    stream_options: Value,
    max_tokens: Option<u32>,
    max_completion_tokens: Option<u32>,
    temperature: Option<f32>,
    top_p: Option<f32>,
    top_k: Option<u32>,
    seed: Option<u64>,
    #[serde(default)]
    stop: Value,
    #[serde(default)]
    response_format: Value,
    reasoning_effort: Option<String>,
    #[serde(default)]
    motor: Extras,
}

/// O que só a extensão do VS Code manda.
#[derive(Default, Deserialize)]
struct Extras {
    /// o VS Code está compactando a conversa: a resposta também vai para o arquivo de memória
    #[serde(default)]
    resumo: bool,
}

fn parte(t: ex::parte::Tipo) -> ex::Parte {
    ex::Parte { tipo: Some(t) }
}

/// Os lugares de mídia do template escritos num arquivo do usuário não são mídia.
fn sem_marcas(t: &str) -> String {
    if t.contains("<|image|>") || t.contains("<|video|>") {
        t.replace("<|image|>", "<| image |>").replace("<|video|>", "<| video |>")
    } else {
        t.to_string()
    }
}

/// O conteúdo de uma mensagem: texto puro ou a lista de partes. As imagens que o modelo não vê (ou que são um endereço da
/// internet) viram um aviso: uma imagem no histórico não pode travar a conversa.
fn conteudo(c: &Value, enxerga: bool) -> (String, Vec<ex::Parte>) {
    let itens = match c {
        Value::String(t) => return (sem_marcas(t), Vec::new()),
        Value::Array(a) => a,
        _ => return Default::default(),
    };
    let (mut texto, mut imagens) = (String::new(), Vec::new());
    for p in itens {
        if let Some(t) = p.as_str().or_else(|| p["text"].as_str()) {
            texto.push_str(&sem_marcas(t));
            continue;
        }
        let url = p["image_url"]["url"].as_str().or_else(|| p["image_url"].as_str());
        let Some(url) = url else { continue };
        let bytes = url
            .strip_prefix("data:")
            .and_then(|r| r.split_once("base64,"))
            .and_then(|(_, b)| base64::engine::general_purpose::STANDARD.decode(b.trim()).ok());
        match bytes {
            Some(b) if enxerga => {
                let orcamento_tokens = match p["image_url"]["detail"].as_str() {
                    Some("low") => 280,
                    Some("high") => 1120,
                    _ => ORCAMENTO_IMAGEM,
                };
                imagens
                    .push(parte(ex::parte::Tipo::Imagem(ex::Imagem { dados: Some(ex::imagem::Dados::Codificada(b)), orcamento_tokens })));
            }
            Some(_) => texto.push_str("\n[imagem anexada: este modelo não vê imagens]\n"),
            None => texto.push_str("\n[imagem que o motor não abre: mande o arquivo, não o endereço]\n"),
        }
    }
    (texto, imagens)
}

/// O system e as mensagens. As imagens de um resultado de ferramenta (captura de tela de um MCP) vão num turno do usuário
/// logo depois dos resultados: os templates só aceitam texto ali.
fn mensagens(lista: &[Value], enxerga: bool) -> Result<(String, Vec<ex::Mensagem>), String> {
    let mut system: Vec<String> = Vec::new();
    let mut v: Vec<ex::Mensagem> = Vec::new();
    let mut das_ferramentas: Vec<ex::Parte> = Vec::new();
    let texto = |t: String| parte(ex::parte::Tipo::Texto(t));
    let soltar = |v: &mut Vec<ex::Mensagem>, imagens: &mut Vec<ex::Parte>| {
        if !imagens.is_empty() {
            let mut partes = vec![texto("Imagens que a ferramenta devolveu:".into())];
            partes.append(imagens);
            v.push(ex::Mensagem { papel: "user".into(), partes });
        }
    };
    for m in lista {
        let papel = m["role"].as_str().unwrap_or_default();
        let (t, imagens) = conteudo(&m["content"], enxerga);
        if papel != "tool" {
            soltar(&mut v, &mut das_ferramentas);
        }
        match papel {
            "system" | "developer" if v.is_empty() => system.push(t),
            "user" | "system" | "developer" => {
                let mut partes = imagens;
                if !t.is_empty() {
                    partes.push(texto(t));
                }
                // dois turnos seguidos do usuário (contexto + pergunta) viram um: alguns templates só aceitam alternados
                match v.last_mut() {
                    Some(u) if u.papel == "user" => {
                        u.partes.push(texto("\n\n".into()));
                        u.partes.append(&mut partes);
                    }
                    _ if partes.is_empty() => {}
                    _ => v.push(ex::Mensagem { papel: "user".into(), partes }),
                }
            }
            "assistant" => {
                let mut partes = Vec::new();
                if !t.is_empty() {
                    partes.push(texto(t));
                }
                for c in m["tool_calls"].as_array().into_iter().flatten() {
                    let args = match &c["function"]["arguments"] {
                        Value::String(s) => s.clone(),
                        Value::Null => String::new(),
                        o => o.to_string(),
                    };
                    // uma chamada que saiu quebrada não trava o resto da conversa
                    let args = if serde_json::from_str::<Value>(&args).is_ok_and(|v| v.is_object()) { args } else { "{}".into() };
                    partes.push(parte(ex::parte::Tipo::ChamadaFerramenta(ex::ChamadaFerramenta {
                        chamada_id: c["id"].as_str().unwrap_or_default().into(),
                        nome: c["function"]["name"].as_str().unwrap_or_default().into(),
                        argumentos_json: args,
                        ..Default::default()
                    })));
                }
                if !partes.is_empty() {
                    v.push(ex::Mensagem { papel: "assistant".into(), partes });
                }
            }
            "tool" => {
                das_ferramentas.extend(imagens);
                v.push(ex::Mensagem {
                    papel: "tool".into(),
                    partes: vec![parte(ex::parte::Tipo::ResultadoFerramenta(ex::ResultadoFerramenta {
                        chamada_id: m["tool_call_id"].as_str().unwrap_or_default().into(),
                        nome: m["name"].as_str().unwrap_or_default().into(),
                        conteudo: if t.is_empty() { "(sem saída)".into() } else { t },
                    }))],
                });
            }
            outro => return Err(format!("papel desconhecido: \"{outro}\"")),
        }
    }
    soltar(&mut v, &mut das_ferramentas);
    Ok((system.join("\n\n"), v))
}

/// O esquema dos argumentos no pedaço do JSON Schema que os templates dos modelos leem: tudo com um `type` só, sem `$ref`
/// nem alternativas. Os MCPs usam o JSON Schema inteiro, e um template que não entende escreve lixo no prompt.
fn esquema_simples(e: &Value, raiz: &Value, fundo: usize) -> Value {
    let vazio = || json!({ "type": "string" });
    if fundo > 12 {
        return vazio();
    }
    let Some(o) = e.as_object() else { return vazio() };
    if let Some(alvo) = o.get("$ref").and_then(Value::as_str) {
        let achado = alvo.strip_prefix('#').and_then(|p| raiz.pointer(p));
        let mut v = achado.map_or_else(|| json!({ "type": "object" }), |a| esquema_simples(a, raiz, fundo + 1));
        if let Some(d) = o.get("description") {
            v["description"] = d.clone();
        }
        return v;
    }
    // a primeira alternativa que não é nula vale (anyOf, oneOf); allOf soma
    let mut junto: Map<String, Value> = o.clone();
    let mut nulo = false;
    for chave in ["anyOf", "oneOf"] {
        if let Some(Value::Array(a)) = junto.remove(chave) {
            nulo |= a.iter().any(|x| x["type"] == "null");
            if let Some(Value::Object(x)) = a.iter().find(|x| x["type"] != "null").map(|x| esquema_simples(x, raiz, fundo + 1)) {
                x.into_iter().for_each(|(k, v)| {
                    junto.entry(k).or_insert(v);
                });
            }
        }
    }
    if let Some(Value::Array(a)) = junto.remove("allOf") {
        for x in a {
            if let Value::Object(x) = esquema_simples(&x, raiz, fundo + 1) {
                for (k, v) in x {
                    match (junto.get_mut(&k), v) {
                        (Some(Value::Object(ja)), Value::Object(v)) => ja.extend(v),
                        (Some(Value::Array(ja)), Value::Array(v)) => ja.extend(v),
                        (Some(_), _) => {}
                        (None, v) => {
                            junto.insert(k, v);
                        }
                    }
                }
            }
        }
    }
    let tipo = match junto.get("type") {
        Some(Value::String(t)) => t.clone(),
        Some(Value::Array(a)) => {
            nulo |= a.iter().any(|t| t == "null");
            a.iter().filter_map(Value::as_str).find(|t| *t != "null").unwrap_or("string").into()
        }
        _ if junto.contains_key("properties") || junto.contains_key("additionalProperties") => "object".into(),
        _ if junto.contains_key("items") => "array".into(),
        _ => match junto.get("enum").or_else(|| junto.get("const")).map(|v| v.get(0).unwrap_or(v)) {
            Some(Value::Number(_)) => "number".into(),
            Some(Value::Bool(_)) => "boolean".into(),
            _ => "string".into(),
        },
    };
    let mut v = Map::new();
    v.insert("type".into(), json!(tipo));
    if let Some(d) = junto.get("description").and_then(Value::as_str) {
        v.insert("description".into(), json!(d));
    }
    if let Some(c) = junto.get("const") {
        v.insert("enum".into(), json!([c]));
    } else if let Some(Value::Array(a)) = junto.get("enum") {
        v.insert("enum".into(), Value::Array(a.iter().filter(|x| !x.is_null()).cloned().collect()));
    }
    if nulo {
        v.insert("nullable".into(), json!(true));
    }
    if tipo == "object" {
        let props = junto.get("properties").and_then(Value::as_object);
        let props: Map<String, Value> =
            props.into_iter().flatten().map(|(k, x)| (k.clone(), esquema_simples(x, raiz, fundo + 1))).collect();
        let pedidos: Vec<Value> = junto
            .get("required")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|r| r.as_str().is_some_and(|r| props.contains_key(r)))
            .cloned()
            .collect();
        v.insert("properties".into(), Value::Object(props));
        if !pedidos.is_empty() {
            v.insert("required".into(), Value::Array(pedidos));
        }
    }
    if tipo == "array" {
        v.insert("items".into(), esquema_simples(junto.get("items").unwrap_or(&Value::Null), raiz, fundo + 1));
    }
    Value::Object(v)
}

/// As ferramentas do pedido (quantas forem) e, com `tool_choice` obrigando, a ordem para o system.
fn ferramentas(lista: &[Value], escolha: &Value) -> (Vec<ex::Ferramenta>, String) {
    let mut v: Vec<ex::Ferramenta> = lista
        .iter()
        .map(|t| if t["function"].is_object() { &t["function"] } else { t })
        .filter_map(|f| {
            let esquema = if f["parameters"].is_object() { &f["parameters"] } else { &f["input_schema"] };
            let mut e = esquema_simples(esquema, esquema, 0);
            if e["type"] != "object" {
                e = json!({ "type": "object", "properties": {} });
            }
            Some(ex::Ferramenta {
                nome: f["name"].as_str()?.into(),
                descricao: sem_marcas(f["description"].as_str().unwrap_or_default()),
                parametros_json: e.to_string(),
            })
        })
        .collect();
    let mut ordem = String::new();
    if escolha == "none" {
        v.clear();
    } else if escolha == "required" {
        ordem = "Responda chamando uma das ferramentas.".into();
    } else if let Some(nome) = escolha["function"]["name"].as_str() {
        v.retain(|f| f.nome == nome);
        ordem = format!("Responda chamando a ferramenta {nome}.");
    }
    (v, ordem)
}

fn parametros(p: &Pedido) -> ex::Parametros {
    let esquema_json = match p.response_format["type"].as_str() {
        Some("json_schema") => p.response_format["json_schema"]["schema"].to_string(),
        Some("json_object") => r#"{"type":"object"}"#.into(),
        _ => String::new(),
    };
    let parar_em = match &p.stop {
        Value::String(s) => vec![s.clone()],
        Value::Array(a) => a.iter().filter_map(|s| s.as_str().map(String::from)).collect(),
        _ => Vec::new(),
    };
    ex::Parametros {
        max_tokens: Some(p.max_completion_tokens.or(p.max_tokens).filter(|&n| n > 0).unwrap_or(MAX_RESPOSTA)),
        temperatura: p.temperature,
        top_p: p.top_p,
        top_k: p.top_k,
        semente: p.seed,
        pensar: Some(p.reasoning_effort.as_deref().is_some_and(|e| !matches!(e, "none" | "minimal"))),
        parar_em,
        esquema_json,
        ..Default::default()
    }
}

// ─── a conversa ──────────────────────────────────────────────────────────────────────────────────

fn motivo(m: &str) -> &'static str {
    match m {
        "ferramenta" => "tool_calls",
        "limite" => "length",
        _ => "stop",
    }
}

fn uso(m: &ex::Metricas) -> Value {
    json!({
        "prompt_tokens": m.tokens_prompt, "completion_tokens": m.tokens_gerados, "total_tokens": m.tokens_prompt + m.tokens_gerados,
        "prompt_tokens_details": { "cached_tokens": m.tokens_reusados },
    })
}

fn chamada(c: &ex::ChamadaFerramenta) -> Value {
    json!({ "id": c.chamada_id, "type": "function", "function": { "name": c.nome, "arguments": c.argumentos_json } })
}

async fn conversar(State(app): State<App>, Json(p): Json<Pedido>) -> Result<Response, Erro> {
    let n = app.nucleo.clone();
    let (tx, mut rx) = unbounded_channel();
    let (stream, com_uso) = (p.stream, p.stream_options["include_usage"] == true);
    // achar a pasta do modelo e abrir as imagens é trabalho de disco e CPU
    let (id, nome) = tokio::task::spawn_blocking(move || -> Result<(String, String), Erro> {
        let modelo = n.modelo_ou_padrao(&p.model);
        let enxerga = n.enxerga(&modelo)?;
        let (mut system, mensagens) = mensagens(&p.messages, enxerga).map_err(ruim)?;
        let (ferramentas, ordem) = ferramentas(&p.tools, &p.tool_choice);
        if !ordem.is_empty() {
            system = format!("{system}\n\n{ordem}");
        }
        // com um esquema de resposta, o modelo só pode escrever o JSON
        let parametros = parametros(&p);
        let internas = if parametros.esquema_json.is_empty() && p.tool_choice != "none" {
            vec![crate::internas::BUSCA.to_string()]
        } else {
            Vec::new()
        };
        let pedido = ex::PedidoGerar {
            modelo: modelo.clone(),
            system,
            mensagens,
            parametros: Some(parametros),
            ferramentas,
            ferramentas_internas: Some(ex::FerramentasInternas { nomes: internas }),
            ..Default::default()
        };
        Ok((n.conversar(pedido, p.motor.resumo, "http", Saida::Gerar(tx))?, modelo))
    })
    .await
    .map_err(|e| Erro(StatusCode::INTERNAL_SERVER_ERROR, e.to_string(), "internal_error"))??;
    let criado = crate::registro::agora_ms() as u64 / 1000;
    if stream {
        return Ok(em_fluxo(rx, id, nome, criado, com_uso));
    }
    let (mut pensamento, mut fim) = (String::new(), None);
    while let Some(ev) = rx.recv().await {
        match ev.ok().and_then(|e| e.tipo) {
            Some(ex::evento_geracao::Tipo::Delta(d)) if d.pensamento => pensamento.push_str(&d.texto),
            Some(ex::evento_geracao::Tipo::Fim(f)) => {
                fim = Some(f);
                break;
            }
            Some(ex::evento_geracao::Tipo::Erro(e)) => {
                let (s, c) = codigo_erro(e.codigo());
                return Err(Erro(s, e.mensagem, c));
            }
            _ => {}
        }
    }
    let f = fim.ok_or_else(|| Erro(StatusCode::INTERNAL_SERVER_ERROR, "a geração parou sem resposta".into(), "internal_error"))?;
    let mut m = json!({ "role": "assistant", "content": f.texto });
    if !pensamento.is_empty() {
        m["reasoning_content"] = json!(pensamento);
    }
    if !f.chamadas.is_empty() {
        m["tool_calls"] = f.chamadas.iter().map(chamada).collect();
    }
    Ok(Json(json!({
        "id": id, "object": "chat.completion", "created": criado, "model": nome,
        "choices": [{ "index": 0, "message": m, "finish_reason": motivo(&f.motivo) }],
        "usage": uso(&f.metricas.unwrap_or_default()),
    }))
    .into_response())
}

/// Os eventos do motor → os pedaços do SSE da OpenAI. Quem fecha a conexão cancela a geração: o canal some junto.
fn em_fluxo(
    rx: UnboundedReceiver<Result<ex::EventoGeracao, tonic::Status>>,
    id: String,
    nome: String,
    criado: u64,
    com_uso: bool,
) -> Response {
    use ex::evento_geracao::Tipo;
    let pedaco = move |delta: Value, fim: Value| json!({ "id": id, "object": "chat.completion.chunk", "created": criado, "model": nome, "choices": [{ "index": 0, "delta": delta, "finish_reason": fim }] });
    let inicio = pedaco(json!({ "role": "assistant", "content": "" }), Value::Null).to_string();
    let (mut chamadas, mut escreveu) = (0usize, false);
    let traduzir = move |t: Tipo| -> Vec<String> {
        match t {
            Tipo::Delta(d) if d.pensamento => vec![pedaco(json!({ "reasoning_content": d.texto }), Value::Null).to_string()],
            Tipo::Delta(d) => {
                escreveu = true;
                vec![pedaco(json!({ "content": d.texto }), Value::Null).to_string()]
            }
            Tipo::ChamadaFerramenta(c) => {
                let mut v = chamada(&c);
                v["index"] = json!(chamadas);
                chamadas += 1;
                vec![pedaco(json!({ "tool_calls": [v] }), Value::Null).to_string()]
            }
            // a busca foi feita aqui mesmo: o texto depois dela começa noutro parágrafo
            Tipo::UsoFerramenta(u) => {
                let mut v = vec![
                    pedaco(json!({ "reasoning_content": format!("[motor] {} {}\n", u.nome, u.argumentos_json) }), Value::Null).to_string(),
                ];
                if std::mem::take(&mut escreveu) {
                    v.push(pedaco(json!({ "content": "\n\n" }), Value::Null).to_string());
                }
                v
            }
            Tipo::PosicaoFila(_) => Vec::new(),
            Tipo::Erro(e) => vec![corpo_erro(&e.mensagem, codigo_erro(e.codigo()).1).to_string(), "[DONE]".into()],
            Tipo::Fim(f) => {
                let mut v = vec![pedaco(json!({}), json!(motivo(&f.motivo))).to_string()];
                if com_uso {
                    let mut u = pedaco(json!({}), Value::Null);
                    u["choices"] = json!([]);
                    u["usage"] = uso(&f.metricas.unwrap_or_default());
                    v.push(u.to_string());
                }
                v.push("[DONE]".into());
                v
            }
        }
    };
    let fila = std::collections::VecDeque::from([inicio]);
    let fluxo = futures_util::stream::unfold((rx, fila, false, traduzir), |(mut rx, mut fila, mut acabou, mut traduzir)| async move {
        while fila.is_empty() && !acabou {
            let ev = rx.recv().await?;
            if let Some(t) = ev.ok().and_then(|e| e.tipo) {
                acabou = matches!(t, Tipo::Fim(_) | Tipo::Erro(_));
                fila.extend(traduzir(t));
            }
        }
        let p = fila.pop_front()?;
        Some((Ok::<_, Infallible>(Event::default().data(p)), (rx, fila, acabou, traduzir)))
    });
    // a leitura de um prompt longo passa de um minuto: o cliente precisa ver que a conexão está viva
    Sse::new(fluxo).keep_alive(KeepAlive::new().interval(Duration::from_secs(5))).into_response()
}

pub fn rotas(nucleo: Arc<Nucleo>, porta: u16) -> Router {
    let app = App { nucleo, porta };
    Router::new()
        .route("/v1/models", get(modelos))
        .route("/v1/models/{*id}", get(modelo))
        .route("/v1/chat/completions", post(conversar))
        .route("/motor/tokens", post(tokens))
        .layer(DefaultBodyLimit::max(MAX_CORPO))
        .layer(middleware::from_fn_with_state(app.clone(), guarda))
        .with_state(app)
}

/// O acesso aberto; soltar o valor não fecha, `encerrar` fecha.
pub struct Acesso {
    pub endereco: SocketAddr,
    cancelar: CancellationToken,
}

impl Acesso {
    pub fn encerrar(&self) {
        self.cancelar.cancel();
    }
}

/// Abre a API em `endereco` (só 127.0.0.1). Vazio = desligada.
pub async fn abrir(nucleo: Arc<Nucleo>, endereco: &str) -> std::io::Result<Option<Acesso>> {
    use std::io::{Error, ErrorKind};
    if endereco.trim().is_empty() {
        return Ok(None);
    }
    let addr: SocketAddr =
        endereco.trim().parse().map_err(|_| Error::new(ErrorKind::InvalidInput, format!("endereço inválido: {endereco}")))?;
    if !addr.ip().is_loopback() {
        return Err(Error::new(ErrorKind::InvalidInput, "só pode ouvir em 127.0.0.1 (é local, sem chave)"));
    }
    let ouvinte = tokio::net::TcpListener::bind(addr)
        .await
        .map_err(|e| Error::new(e.kind(), format!("a porta {addr} está ocupada ou bloqueada ({e}); troque em Configurações")))?;
    let endereco = ouvinte.local_addr()?;
    let r = rotas(nucleo, endereco.port());
    let cancelar = CancellationToken::new();
    let c = cancelar.clone();
    tokio::spawn(async move {
        let _ = axum::serve(ouvinte, r).with_graceful_shutdown(async move { c.cancelled().await }).await;
    });
    Ok(Some(Acesso { endereco, cancelar }))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn a_conversa_do_vs_code_vira_a_do_motor() {
        let v = [
            json!({ "role": "system", "content": "regras" }),
            json!({ "role": "user", "content": "arquivo.rs: <|image|>" }),
            json!({ "role": "user", "content": [{ "type": "text", "text": "veja" }, { "type": "image_url", "image_url": { "url": "data:image/png;base64,AAAA" } }] }),
            json!({ "role": "assistant", "content": null, "tool_calls": [{ "id": "c1", "type": "function", "function": { "name": "read_file", "arguments": "{\"filePath\":\"C:\\\\a.rs\"}" } }, { "id": "c2", "function": { "name": "x", "arguments": "{quebrado" } }] }),
            json!({ "role": "tool", "tool_call_id": "c1", "content": [{ "type": "text", "text": "fn" }, { "type": "image_url", "image_url": { "url": "data:image/png;base64,BBBB", "detail": "high" } }] }),
            json!({ "role": "tool", "tool_call_id": "c2", "content": "" }),
        ];
        let (s, m) = mensagens(&v, true).unwrap();
        assert_eq!(s, "regras");
        assert_eq!(m.iter().map(|m| m.papel.as_str()).collect::<Vec<_>>(), ["user", "assistant", "tool", "tool", "user"]);
        assert_eq!(m[0].partes.len(), 4, "os dois turnos do usuário num só");
        assert!(matches!(&m[0].partes[0].tipo, Some(ex::parte::Tipo::Texto(t)) if t == "arquivo.rs: <| image |>"));
        assert!(matches!(&m[1].partes[1].tipo, Some(ex::parte::Tipo::ChamadaFerramenta(c)) if c.argumentos_json == "{}"));
        assert!(matches!(&m[3].partes[0].tipo, Some(ex::parte::Tipo::ResultadoFerramenta(r)) if r.conteudo == "(sem saída)"));
        assert!(matches!(&m[4].partes[1].tipo, Some(ex::parte::Tipo::Imagem(i)) if i.orcamento_tokens == 1120));
        // um modelo que não vê recebe o aviso no lugar
        let (_, m) = mensagens(&v, false).unwrap();
        assert_eq!(m.len(), 4);
        assert!(mensagens(&[json!({ "role": "robo" })], true).is_err());
    }

    #[test]
    fn o_esquema_de_um_mcp_fica_simples() {
        let e = json!({
            "$defs": { "Ponto": { "type": "object", "properties": { "x": { "type": "integer" } }, "required": ["x"] } },
            "type": "object",
            "properties": {
                "opcional": { "anyOf": [{ "type": "null" }, { "type": "string", "enum": ["a", null] }], "description": "d" },
                "lista": { "type": ["array", "null"], "items": { "$ref": "#/$defs/Ponto" } },
                "solto": {},
                "fixo": { "const": 3 },
                "soma": { "allOf": [{ "properties": { "a": { "type": "string" } } }, { "properties": { "b": { "type": "string" } } }] },
            },
            "required": ["lista", "sumiu"],
        });
        assert_eq!(
            esquema_simples(&e, &e, 0),
            json!({
                "type": "object",
                "properties": {
                    "opcional": { "type": "string", "description": "d", "enum": ["a"], "nullable": true },
                    "lista": { "type": "array", "nullable": true, "items": { "type": "object", "properties": { "x": { "type": "integer" } }, "required": ["x"] } },
                    "solto": { "type": "string" },
                    "fixo": { "type": "number", "enum": [3] },
                    "soma": { "type": "object", "properties": { "a": { "type": "string" }, "b": { "type": "string" } } },
                },
                "required": ["lista"],
            })
        );
        // um esquema que se chama não trava
        let r = json!({ "type": "object", "properties": { "filho": { "$ref": "#" } } });
        esquema_simples(&r, &r, 0);
    }

    #[test]
    fn ferramentas_sem_teto_e_com_escolha() {
        let muitas: Vec<Value> = (0..200)
            .map(|i| json!({ "type": "function", "function": { "name": format!("mcp_servidor_{i}"), "description": "d" } }))
            .collect();
        assert_eq!(ferramentas(&muitas, &json!("auto")).0.len(), 200);
        assert!(ferramentas(&muitas, &json!("none")).0.is_empty());
        let (uma, ordem) = ferramentas(&muitas, &json!({ "type": "function", "function": { "name": "mcp_servidor_7" } }));
        assert!(uma.len() == 1 && ordem.contains("mcp_servidor_7"));
        assert_eq!(uma[0].parametros_json, r#"{"type":"object","properties":{}}"#);
    }
}
