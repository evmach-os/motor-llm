//! Testes dos modelos online, todos contra o provedor FALSO (`falso.rs`, em 127.0.0.1): nenhuma chamada sai da
//! máquina. As chaves daqui são inventadas.

use super::falso::{Resposta, Servidor};
use super::formato::{Ev, Think};
use super::gerar::{Parada, extrair_json};
use super::http::{Sse, classificar, limpar};
use super::*;
use crate::geracao::{Depuracao, PedidoGeracao};
use crate::registro::Registro;
use crate::saida::Saida;
use crate::sessao::{Mensagem, Sessao};
use prost::Message;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use tokio::sync::mpsc;

const CHAVE_ANTHROPIC: &str = "sk-ant-api03-FALSA0123456789abcdefXYZ";
const CHAVE_OPENAI: &str = "sk-proj-FALSA9876543210zyxwvuTSR";

fn pasta(nome: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("motor-llm-online-{nome}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

/// Um `Online` com o consentimento aceito, a chave do provedor e a URL apontando para o servidor falso.
fn online(nome: &str, provedor: &str, chave: &str, url: &str) -> Online {
    let o = Online::abrir(&pasta(nome));
    o.aceitar(VERSAO_TEXTO, "teste").unwrap();
    o.gravar_chave(provedor, chave).unwrap();
    o.gravar_url(provedor, url).unwrap();
    o
}

struct Coleta {
    rx: mpsc::UnboundedReceiver<Result<ex::EventoGeracao, tonic::Status>>,
}

impl Coleta {
    fn deltas(&mut self) -> (String, String) {
        let (mut t, mut p) = (String::new(), String::new());
        while let Ok(Ok(e)) = self.rx.try_recv() {
            if let Some(ex::evento_geracao::Tipo::Delta(d)) = e.tipo {
                if d.pensamento { p.push_str(&d.texto) } else { t.push_str(&d.texto) }
            }
        }
        (t, p)
    }
}

fn pedido(parametros: ex::Parametros) -> (PedidoGeracao, Coleta, Arc<AtomicBool>) {
    let (tx, rx) = mpsc::unbounded_channel();
    let cancelado = Arc::new(AtomicBool::new(false));
    let p = PedidoGeracao {
        id: "p-1".into(),
        origem: "teste".into(),
        parametros,
        depuracao: Depuracao::default(),
        saida: Saida::Gerar(tx),
        cancelado: cancelado.clone(),
        chegada: Instant::now(),
        efemero: false,
        ferramentas_internas: None,
        conversa: None,
    };
    (p, Coleta { rx }, cancelado)
}

fn sessao(modelo: &str, pergunta: &str) -> Sessao {
    let mut s = Sessao::nova("s-1".into(), format!("{modelo}@online"), modelo.into(), "Você é um ajudante.".into());
    s.mensagens.push(Mensagem::texto("user", pergunta));
    s
}

fn registro(nome: &str) -> Registro {
    Registro::novo(pasta(&format!("{nome}-reg")))
}

// ─── consentimento ───────────────────────────────────────────────────────────────────────────────

#[test]
fn consentimento_bloqueia_persiste_e_revoga() {
    let dir = pasta("consentimento");
    let o = Online::abrir(&dir);
    assert!(!o.aceito());
    let f = o.exigir("anthropic:claude-haiku-5-5").unwrap_err();
    assert_eq!(f.codigo, ex::CodigoErro::ConsentimentoOnline);
    assert_eq!(f.motivo, "consentimento_online");
    assert_eq!(f.status().code(), tonic::Code::FailedPrecondition);
    assert_eq!(f.status().metadata().get("motivo").unwrap(), "consentimento_online");
    // sem consentimento, nem adicionar à lista
    assert_eq!(o.adicionar_modelo("anthropic:claude-haiku-5-5").unwrap_err().codigo, ex::CodigoErro::ConsentimentoOnline);
    // aceitar um texto de outra versão não vale
    assert!(o.aceitar(VERSAO_TEXTO + 1, "teste").is_err());
    assert!(!o.aceito());

    o.aceitar(VERSAO_TEXTO, "painel").unwrap();
    assert!(o.aceito());
    let c = o.consentimento_ex();
    assert!(c.aceito && c.aceito_em_unix_ms > 0 && c.aceito_por == "painel" && c.texto.contains("custos"));
    // aceitou uma vez → vale depois de reabrir
    let reaberto = Online::abrir(&dir);
    assert!(reaberto.aceito());
    // sem chave: o erro agora é outro (com o motivo sem_chave)
    let f = reaberto.exigir("anthropic:claude-haiku-5-5").unwrap_err();
    assert_eq!((f.codigo, f.motivo.as_str()), (ex::CodigoErro::ProvedorOnline, "sem_chave"));

    reaberto.revogar().unwrap();
    assert!(!reaberto.aceito());
    assert!(!Online::abrir(&dir).aceito());
    assert!(Online::abrir(&dir).consentimento_ex().revogado_em_unix_ms > 0);
}

#[test]
fn nomes_online() {
    assert!(parece_online("anthropic:claude-opus-5-5") && !parece_online("gemma-4-E2B-it"));
    let a = separar(" openrouter:anthropic/claude-sonnet-5-5 ").unwrap();
    assert_eq!((a.provedor.id, a.modelo.as_str()), ("openrouter", "anthropic/claude-sonnet-5-5"));
    assert_eq!(separar("xyz:modelo").unwrap_err().codigo, ex::CodigoErro::ModeloInexistente);
    assert!(separar("openai:").is_err());
    assert!(separar("openai:com espaço").is_err());
}

// ─── chaves ──────────────────────────────────────────────────────────────────────────────────────

#[test]
fn chave_nao_vaza() {
    let dir = pasta("chave");
    let o = Online::abrir(&dir);
    o.gravar_chave("anthropic", CHAVE_ANTHROPIC).unwrap();
    // no disco, cifrada (DPAPI no Windows)
    let bytes = std::fs::read(dir.join("online").join("anthropic.chave")).unwrap();
    if cfg!(windows) {
        assert!(!String::from_utf8_lossy(&bytes).contains(CHAVE_ANTHROPIC));
    }
    // reabre e lê de volta
    assert_eq!(Online::abrir(&dir).chave("anthropic").as_deref(), Some(CHAVE_ANTHROPIC));
    // a tela só vê a máscara
    let m = o.mascara("anthropic").unwrap();
    assert!(!m.contains("FALSA0123456789") && m.ends_with("fXYZ"), "{m}");
    // o contrato só diz SE há chave
    let estado = o.estado_ex();
    assert!(estado.provedores.iter().any(|p| p.id == "anthropic" && p.chave_configurada));
    let bytes = estado.encode_to_vec();
    assert!(!String::from_utf8_lossy(&bytes).contains(CHAVE_ANTHROPIC));
    assert!(!format!("{estado:?}").contains(CHAVE_ANTHROPIC));
    // online.json não tem chave
    let _ = o.gravar_url("anthropic", "https://proxy.exemplo/v1");
    assert!(!std::fs::read_to_string(dir.join("online.json")).unwrap().contains("FALSA"));
    // apagar
    o.apagar_chave("anthropic").unwrap();
    assert!(o.chave("anthropic").is_none() && Online::abrir(&dir).chave("anthropic").is_none());
    // chave com espaço é recusada; URL sem https também
    assert!(o.gravar_chave("anthropic", "sk ant").is_err());
    assert!(o.gravar_url("openai", "http://exemplo.com").is_err());
    assert!(o.gravar_url("openai", "http://127.0.0.1:8080/v1").is_ok());
}

#[test]
fn limpar_tira_chaves_das_mensagens() {
    let m = format!("Invalid API key: {CHAVE_OPENAI}. Also xai-ABCDEFGHIJKLMNOP and nvapi-1234567890abcdef and AIzaSyA1234567890");
    let l = limpar(&m, CHAVE_OPENAI);
    assert!(!l.contains("FALSA") && !l.contains("ABCDEFGHIJ") && !l.contains("1234567890abcdef") && !l.contains("SyA1234567890"), "{l}");
    // palavras comuns ficam
    assert_eq!(limpar("task-force sk-1 ok", ""), "task-force sk-1 ok");
}

#[test]
fn classifica_erros_http() {
    let c = |s, corpo: &str| classificar(s, corpo, CHAVE_OPENAI).motivo;
    assert_eq!(c(401, r#"{"error":{"message":"bad key"}}"#), "chave_invalida");
    assert_eq!(c(402, "{}"), "cota");
    assert_eq!(c(404, r#"{"error":{"message":"model not found"}}"#), "modelo_inexistente");
    assert_eq!(c(429, r#"{"error":{"message":"Rate limit reached"}}"#), "limite_taxa");
    assert_eq!(c(429, r#"{"error":{"type":"insufficient_quota","message":"You exceeded your current quota"}}"#), "cota");
    assert_eq!(c(529, r#"{"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#), "provedor_fora");
    assert_eq!(c(400, r#"{"error":{"message":"prompt is too long: 300000 tokens > 200000 maximum"}}"#), "contexto");
    assert_eq!(c(400, r#"{"error":{"message":"The model `x` does not exist"}}"#), "modelo_inexistente");
    // a mensagem do provedor vem junto, sem a chave
    let e = classificar(401, &format!(r#"{{"error":{{"message":"Incorrect API key provided: {CHAVE_OPENAI}"}}}}"#), CHAVE_OPENAI);
    assert!(e.mensagem.contains("Incorrect API key") && !e.mensagem.contains("FALSA"));
}

// ─── fluxo ───────────────────────────────────────────────────────────────────────────────────────

#[test]
fn sse_think_e_parada() {
    let mut s = Sse::default();
    assert_eq!(s.empurrar("event: ping"), None);
    assert_eq!(s.empurrar("data: {}"), None);
    assert_eq!(s.empurrar(""), Some(("ping".into(), "{}".into())));
    assert_eq!(s.empurrar(": OPENROUTER PROCESSING"), None);
    assert_eq!(s.empurrar("data: a\r"), None);
    assert_eq!(s.empurrar("data: b"), None);
    assert_eq!(s.soltar(), Some((String::new(), "a\nb".into())));

    let mut t = Think::default();
    let mut ev = Vec::new();
    for p in ["<th", "ink>pensa", "ndo</thi", "nk>\nresposta"] {
        ev.extend(t.empurrar(p));
    }
    ev.extend(t.terminar());
    let pens: String = ev.iter().filter_map(|e| if let Ev::Pensamento(x) = e { Some(x.as_str()) } else { None }).collect();
    let txt: String = ev.iter().filter_map(|e| if let Ev::Texto(x) = e { Some(x.as_str()) } else { None }).collect();
    assert_eq!((pens.as_str(), txt.as_str()), ("pensando", "resposta"));

    let mut p = Parada::nova(&["FIM".into()]);
    let mut saiu = p.empurrar("um dois F");
    saiu += &p.empurrar("I");
    saiu += &p.empurrar("M e mais");
    assert!(p.parou);
    assert_eq!(saiu, "um dois ");

    assert_eq!(extrair_json("```json\n{\"a\": 1}\n```").as_deref(), Some("{\"a\": 1}"));
    assert_eq!(extrair_json("Claro! {\"a\": [1]} pronto").as_deref(), Some("{\"a\": [1]}"));
    assert_eq!(extrair_json("nada"), None);
}

// ─── Anthropic ───────────────────────────────────────────────────────────────────────────────────

fn fluxo_anthropic() -> Resposta {
    Resposta::sse(&[
        (
            "message_start",
            r#"{"type":"message_start","message":{"id":"msg_1","usage":{"input_tokens":20,"cache_read_input_tokens":80,"cache_creation_input_tokens":0,"output_tokens":1}}}"#,
        ),
        (
            "content_block_start",
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":"","signature":""}}"#,
        ),
        ("content_block_delta", r#"{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"Vou somar."}}"#),
        ("content_block_delta", r#"{"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"ASSINATURA"}}"#),
        ("content_block_stop", r#"{"type":"content_block_stop","index":0}"#),
        ("ping", r#"{"type":"ping"}"#),
        ("content_block_start", r#"{"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}}"#),
        ("content_block_delta", r#"{"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"Vou ver "}}"#),
        ("content_block_delta", r#"{"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"o clima."}}"#),
        ("content_block_stop", r#"{"type":"content_block_stop","index":1}"#),
        (
            "content_block_start",
            r#"{"type":"content_block_start","index":2,"content_block":{"type":"tool_use","id":"toolu_9","name":"clima","input":{}}}"#,
        ),
        (
            "content_block_delta",
            r#"{"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":"{\"cidade\": "}}"#,
        ),
        (
            "content_block_delta",
            r#"{"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":"\"Recife\"}"}}"#,
        ),
        ("content_block_stop", r#"{"type":"content_block_stop","index":2}"#),
        ("message_delta", r#"{"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":42}}"#),
        ("message_stop", r#"{"type":"message_stop"}"#),
    ])
}

#[test]
fn anthropic_fluxo_completo() {
    let srv = Servidor::subir(vec![fluxo_anthropic()]);
    let o = online("anthropic", "anthropic", CHAVE_ANTHROPIC, &srv.url);
    let reg = registro("anthropic");
    let mut s = sessao("anthropic:claude-sonnet-5-5", "Como está o tempo em Recife?");
    s.ferramentas = vec![ex::Ferramenta {
        nome: "clima".into(),
        descricao: "o clima".into(),
        parametros_json: r#"{"type":"object","properties":{"cidade":{"type":"string"}}}"#.into(),
    }];
    let (p, mut col, _) =
        pedido(ex::Parametros { pensar: Some(true), temperatura: Some(0.7), max_tokens: Some(300), ..Default::default() });
    let r = gerar::gerar(&o, &reg, "anthropic:claude-sonnet-5-5", &mut s, &p, crate::config::NivelDetalhe::Depuracao).unwrap();

    // o pedido
    let rec = srv.recebidos();
    assert_eq!(rec.len(), 1);
    let q = &rec[0];
    assert_eq!((q.metodo.as_str(), q.caminho.as_str()), ("POST", "/messages"));
    assert_eq!(q.cabecalho("x-api-key"), Some(CHAVE_ANTHROPIC));
    assert_eq!(q.cabecalho("anthropic-version"), Some(formato::VERSAO_ANTHROPIC));
    let j = q.json();
    assert_eq!(j["model"], "claude-sonnet-5-5");
    assert_eq!(j["stream"], true);
    assert_eq!(j["system"], "Você é um ajudante.");
    assert_eq!(j["thinking"]["type"], "adaptive");
    assert_eq!(j["output_config"]["effort"], "high");
    assert!(j.get("temperature").is_none(), "a API atual recusa temperature");
    assert_eq!(j["tools"][0]["input_schema"]["properties"]["cidade"]["type"], "string");
    assert_eq!(j["max_tokens"], 300 + 8192);
    assert_eq!(j["messages"][0]["role"], "user");

    // o fluxo
    let (texto, pens) = col.deltas();
    assert_eq!((texto.as_str(), pens.as_str()), ("Vou ver o clima.", "Vou somar."));
    assert_eq!(r.fim.motivo, "ferramenta");
    assert_eq!(r.fim.chamadas.len(), 1);
    let c = &r.fim.chamadas[0];
    assert_eq!((c.chamada_id.as_str(), c.nome.as_str()), ("toolu_9", "clima"));
    assert_eq!(serde_json::from_str::<serde_json::Value>(&c.argumentos_json).unwrap()["cidade"], "Recife");
    let m = r.fim.metricas.unwrap();
    assert_eq!((m.tokens_prompt, m.tokens_reusados, m.tokens_gerados), (100, 80, 42));
    assert_eq!((m.provedor.as_str(), m.dispositivo.as_str()), ("anthropic", "online"));
    // 100 de entrada × US$ 2/M + 42 de saída × US$ 10/M
    assert!((m.custo_usd - (100.0 * 2.0 + 42.0 * 10.0) / 1e6).abs() < 1e-12, "{}", m.custo_usd);

    // a sessão guarda os blocos com a assinatura, e o próximo turno manda de volta iguais
    let ultima = s.mensagens.last().unwrap();
    let blocos = &ultima.bruto.as_ref().unwrap()["anthropic"];
    assert_eq!(blocos[0]["signature"], "ASSINATURA");
    assert_eq!(blocos[2]["input"]["cidade"], "Recife");
    let mut res = Mensagem::texto("tool", "29 °C, sol");
    res.chamada_id = "toolu_9".into();
    s.mensagens.push(res);
    srv.trocar(vec![Resposta::sse(&[
        ("message_start", r#"{"type":"message_start","message":{"usage":{"input_tokens":150,"output_tokens":1}}}"#),
        ("content_block_start", r#"{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}"#),
        ("content_block_delta", r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Faz 29 °C."}}"#),
        ("message_delta", r#"{"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":5}}"#),
        ("message_stop", r#"{"type":"message_stop"}"#),
    ])]);
    let (p, _col, _) = pedido(ex::Parametros::default());
    let r = gerar::gerar(&o, &reg, "anthropic:claude-sonnet-5-5", &mut s, &p, crate::config::NivelDetalhe::Nenhum).unwrap();
    assert_eq!((r.fim.texto.as_str(), r.fim.motivo.as_str()), ("Faz 29 °C.", "fim"));
    let j = srv.recebidos()[1].json();
    let msgs = j["messages"].as_array().unwrap();
    assert_eq!(msgs.len(), 3);
    assert_eq!(msgs[1]["content"][0]["signature"], "ASSINATURA");
    assert_eq!(msgs[2]["content"][0]["type"], "tool_result");
    assert_eq!(msgs[2]["content"][0]["tool_use_id"], "toolu_9");
    // sem pensar: sem `thinking`, esforço baixo
    assert!(j.get("thinking").is_none());
    assert_eq!(j["output_config"]["effort"], "low");

    // o registro (Depuração) tem o pedido, mas nunca a chave
    let (hist, _) = reg.historico(0);
    let tudo = serde_json::to_string(&hist).unwrap();
    assert!(tudo.contains("pedido para Anthropic"));
    assert!(!tudo.contains(CHAVE_ANTHROPIC) && !tudo.contains("FALSA"));
}

/// O histórico refeito de fora (`Parte.chamada_ferramenta`) não tem os blocos do provedor: a chamada vai no formato de cada um.
#[test]
fn a_chamada_do_historico_vai_no_formato_de_cada_provedor() {
    let c = ex::ChamadaFerramenta { chamada_id: "t1".into(), nome: "clima".into(), argumentos_json: r#"{"cidade":"Natal"}"#.into(), ..Default::default() };
    let conversa = |modelo: &str| {
        let mut s = sessao(modelo, "E o tempo?");
        s.mensagens.push(Mensagem { partes: Vec::new(), chamadas: vec![c.clone()], ..Mensagem::texto("assistant", "") });
        s.mensagens.push(Mensagem { chamada_id: "t1".into(), nome_ferramenta: "clima".into(), ..Mensagem::texto("tool", "28 °C") });
        s
    };
    let srv = Servidor::subir(vec![fluxo_anthropic()]);
    let o = online("hist-a", "anthropic", CHAVE_ANTHROPIC, &srv.url);
    let (p, _c, _) = pedido(ex::Parametros::default());
    gerar::gerar(&o, &registro("hist-a"), "anthropic:claude-opus-5-6", &mut conversa("anthropic:claude-opus-5-6"), &p, crate::config::NivelDetalhe::Nenhum).unwrap();
    let q = srv.recebidos().remove(0);
    let m = q.json()["messages"].clone();
    assert_eq!((m[1]["content"][0]["type"].as_str(), m[1]["content"][0]["input"]["cidade"].as_str()), (Some("tool_use"), Some("Natal")));
    assert_eq!(m[2]["content"][0]["tool_use_id"], "t1");
    // o 5.6 descarta o raciocínio que não vale mais em vez de recusar a conversa
    assert_eq!(q.cabecalho("anthropic-beta"), Some("thinking-binding-controls-2026-08-01"));
    assert_eq!(q.json()["thinking"]["block_binding"]["prefix_mismatch_behavior"], "drop_block");

    let srv = Servidor::subir(vec![Resposta::sse(&[("", r#"{"choices":[{"index":0,"delta":{"content":"Sol."},"finish_reason":"stop"}]}"#), ("", "[DONE]")])]);
    let o = online("hist-o", "openai", CHAVE_ANTHROPIC, &srv.url);
    let (p, _c, _) = pedido(ex::Parametros::default());
    gerar::gerar(&o, &registro("hist-o"), "openai:gpt-6-luna", &mut conversa("openai:gpt-6-luna"), &p, crate::config::NivelDetalhe::Nenhum).unwrap();
    let j = srv.recebidos()[0].json();
    let m = j["messages"].as_array().unwrap();
    let a = m.iter().find(|m| m["role"] == "assistant").unwrap();
    assert_eq!((a["tool_calls"][0]["id"].as_str(), a["tool_calls"][0]["function"]["name"].as_str()), (Some("t1"), Some("clima")));
    assert_eq!(m.last().unwrap()["tool_call_id"], "t1");
}

#[test]
fn o_preco_e_o_contexto_so_quando_ha_fonte() {
    let o = online("preco", "openai", CHAVE_ANTHROPIC, "http://127.0.0.1:1");
    let de = |m: &str| separar(m).map(|a| (o.preco(&a), o.contexto(&a))).unwrap();
    assert_eq!(de("anthropic:claude-opus-5-6"), ((4.0, 20.0), 1_000_000));
    assert_eq!(de("openai:gpt-6.2-sol"), ((2.0, 10.0), 1_050_000));
    // sem fonte, zero aqui e ausente no contrato
    assert_eq!(de("openai:um-modelo-novo"), ((0.0, 0.0), 0));
    assert_eq!(de("nvidia:nvidia/nemotron-3-ultra-550b-a55b"), ((0.0, 0.0), 0));
}

#[test]
fn anthropic_json_por_esquema_e_imagem() {
    let srv = Servidor::subir(vec![Resposta::sse(&[
        ("message_start", r#"{"type":"message_start","message":{"usage":{"input_tokens":10,"output_tokens":1}}}"#),
        ("content_block_start", r#"{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}"#),
        ("content_block_delta", r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"{\"cor\":\"verde\"}"}}"#),
        ("message_delta", r#"{"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":6}}"#),
        ("message_stop", r#"{"type":"message_stop"}"#),
    ])]);
    let o = online("anthropic-json", "anthropic", CHAVE_ANTHROPIC, &srv.url);
    let mut s = sessao("anthropic:claude-haiku-5-5", "Que cor?");
    let img = crate::multimodal::preparar(&ex::Imagem {
        dados: Some(ex::imagem::Dados::Pixels(ex::Pixels {
            largura: 2,
            altura: 2,
            passo: 0,
            formato: ex::FormatoPixel::Rgb8 as i32,
            dados: [0u8, 255, 0].repeat(4),
        })),
        orcamento_tokens: 70,
    })
    .unwrap();
    s.mensagens[0].partes.push(crate::sessao::ParteSessao::Imagem(img));
    let (p, _c, _) =
        pedido(ex::Parametros { esquema_json: r#"{"type":"object","properties":{"cor":{"type":"string"}}}"#.into(), ..Default::default() });
    let r = gerar::gerar(&o, &registro("aj"), "anthropic:claude-haiku-5-5", &mut s, &p, crate::config::NivelDetalhe::Nenhum).unwrap();
    assert_eq!(r.fim.texto, r#"{"cor":"verde"}"#);
    let j = srv.recebidos()[0].json();
    assert_eq!(j["output_config"]["format"]["type"], "json_schema");
    assert_eq!(j["output_config"]["format"]["schema"]["properties"]["cor"]["type"], "string");
    let conteudo = j["messages"][0]["content"].as_array().unwrap();
    assert!(conteudo.iter().any(|b| b["type"] == "image" && b["source"]["media_type"] == "image/jpeg"));
}

// ─── compatível com OpenAI ───────────────────────────────────────────────────────────────────────

#[test]
fn openai_fluxo_completo() {
    let srv = Servidor::subir(vec![Resposta::sse(&[
        ("", r#"{"choices":[{"index":0,"delta":{"role":"assistant","reasoning_content":"Pensando"}}]}"#),
        ("", r#"{"choices":[{"index":0,"delta":{"content":"Olá, "}}]}"#),
        ("", r#"{"choices":[{"index":0,"delta":{"content":"mundo."}}]}"#),
        (
            "",
            r#"{"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":"call_1","type":"function","function":{"name":"clima","arguments":""}}]}}]}"#,
        ),
        ("", r#"{"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"function":{"arguments":"{\"cidade\":"}}]}}]}"#),
        ("", r#"{"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"function":{"arguments":"\"Natal\"}"}}]}}]}"#),
        ("", r#"{"choices":[{"index":0,"delta":{},"finish_reason":"tool_calls"}]}"#),
        ("", r#"{"choices":[],"usage":{"prompt_tokens":50,"completion_tokens":12,"prompt_tokens_details":{"cached_tokens":10}}}"#),
        ("", "[DONE]"),
    ])]);
    let o = online("deepseek", "deepseek", CHAVE_OPENAI, &srv.url);
    let mut s = sessao("deepseek:deepseek-v4-pro", "Tempo em Natal?");
    s.ferramentas =
        vec![ex::Ferramenta { nome: "clima".into(), descricao: "o clima".into(), parametros_json: r#"{"type":"object"}"#.into() }];
    let (p, mut col, _) =
        pedido(ex::Parametros { pensar: Some(true), temperatura: Some(0.5), parar_em: vec!["###".into()], ..Default::default() });
    let r = gerar::gerar(&o, &registro("ds"), "deepseek:deepseek-v4-pro", &mut s, &p, crate::config::NivelDetalhe::Nenhum).unwrap();
    let q = &srv.recebidos()[0];
    assert_eq!(q.caminho, "/chat/completions");
    assert_eq!(q.cabecalho("authorization"), Some(format!("Bearer {CHAVE_OPENAI}").as_str()));
    let j = q.json();
    assert_eq!(j["model"], "deepseek-v4-pro");
    assert_eq!(j["messages"][0]["role"], "system");
    assert_eq!(j["stream_options"]["include_usage"], true);
    assert_eq!(j["thinking"]["type"], "enabled");
    assert_eq!(j["tools"][0]["type"], "function");
    assert_eq!(j["temperature"], 0.5);
    assert_eq!(j["stop"][0], "###");
    let (texto, pens) = col.deltas();
    assert_eq!((texto.as_str(), pens.as_str()), ("Olá, mundo.", "Pensando"));
    assert_eq!(r.fim.motivo, "ferramenta");
    assert_eq!(r.fim.chamadas[0].chamada_id, "call_1");
    assert_eq!(r.fim.chamadas[0].argumentos_json, r#"{"cidade":"Natal"}"#);
    let m = r.fim.metricas.unwrap();
    assert_eq!((m.tokens_prompt, m.tokens_reusados, m.tokens_gerados), (50, 10, 12));
    // DeepSeek quer o reasoning_content de volta no ciclo de ferramentas
    let bruto = &s.mensagens.last().unwrap().bruto.as_ref().unwrap()["openai"];
    assert_eq!(bruto["reasoning_content"], "Pensando");
    assert_eq!(bruto["tool_calls"][0]["id"], "call_1");
}

#[test]
fn openai_familia_por_provedor() {
    // Google: JSON por esquema no response_format; OpenAI: max_completion_tokens e sem temperature
    let fim =
        Resposta::sse(&[("", r#"{"choices":[{"index":0,"delta":{"content":"{\"ok\":true}"},"finish_reason":"stop"}]}"#), ("", "[DONE]")]);
    let srv = Servidor::subir(vec![fim]);
    let esquema = ex::Parametros { esquema_json: r#"{"type":"object"}"#.into(), temperatura: Some(0.3), ..Default::default() };

    let o = online("google", "google", "AIzaSyFALSA_0123456789abcdef", &srv.url);
    let mut s = sessao("google:gemini-3.8-flash", "ok?");
    let (p, _c, _) = pedido(esquema.clone());
    let r = gerar::gerar(&o, &registro("g"), "google:gemini-3.8-flash", &mut s, &p, crate::config::NivelDetalhe::Nenhum).unwrap();
    assert_eq!(r.fim.texto, r#"{"ok":true}"#);
    let j = srv.recebidos()[0].json();
    assert_eq!(j["response_format"]["type"], "json_schema");
    assert_eq!(j["reasoning_effort"], "low");

    let o = online("openai", "openai", CHAVE_OPENAI, &srv.url);
    let mut s = sessao("openai:gpt-6.2-sol", "ok?");
    let (p, _c, _) = pedido(esquema.clone());
    gerar::gerar(&o, &registro("o"), "openai:gpt-6.2-sol", &mut s, &p, crate::config::NivelDetalhe::Nenhum).unwrap();
    let j = srv.recebidos()[1].json();
    assert!(j.get("max_completion_tokens").is_some() && j.get("max_tokens").is_none());
    assert!(j.get("temperature").is_none(), "os modelos de raciocínio da OpenAI recusam temperature");

    // NVIDIA: sem response_format; a regra do JSON vai no system; o raciocínio pelo chat_template_kwargs
    let o = online("nvidia", "nvidia", "nvapi-FALSA0123456789abcdef", &srv.url);
    let mut s = sessao("nvidia:nvidia/nemotron-3-super-120b-a12b", "ok?");
    let (p, _c, _) = pedido(esquema);
    gerar::gerar(&o, &registro("n"), "nvidia:nvidia/nemotron-3-super-120b-a12b", &mut s, &p, crate::config::NivelDetalhe::Nenhum).unwrap();
    let j = srv.recebidos()[2].json();
    assert!(j.get("response_format").is_none());
    assert!(j["messages"][0]["content"].as_str().unwrap().contains("JSON Schema"));
    assert_eq!(j["chat_template_kwargs"]["enable_thinking"], false);
}

#[test]
fn openai_think_no_texto_e_custo_do_openrouter() {
    let srv = Servidor::subir(vec![Resposta::sse(&[
        ("", r#"{"choices":[{"index":0,"delta":{"content":"<think>hmm"}}]}"#),
        ("", r#"{"choices":[{"index":0,"delta":{"content":"</think>Resposta"}}]}"#),
        (
            "",
            r#"{"choices":[{"index":0,"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":7,"completion_tokens":3,"cost":0.00042}}"#,
        ),
        ("", "[DONE]"),
    ])]);
    let o = online("openrouter", "openrouter", "sk-or-v1-FALSA0123456789abcdef", &srv.url);
    let mut s = sessao("openrouter:qualquer/modelo", "oi");
    let (p, mut col, _) = pedido(ex::Parametros::default());
    let r = gerar::gerar(&o, &registro("or"), "openrouter:qualquer/modelo", &mut s, &p, crate::config::NivelDetalhe::Nenhum).unwrap();
    let (t, pe) = col.deltas();
    assert_eq!((t.as_str(), pe.as_str()), ("Resposta", "hmm"));
    assert_eq!(r.fim.metricas.unwrap().custo_usd, 0.00042);
    let q = &srv.recebidos()[0];
    assert_eq!(q.cabecalho("x-title"), Some("EvMach Motor LLM"));
    assert_eq!(q.json()["reasoning"]["enabled"], false);
}

// ─── erros, repetição, cancelamento ──────────────────────────────────────────────────────────────

#[test]
fn repete_limite_de_taxa_e_depois_responde() {
    let ok = Resposta::sse(&[("", r#"{"choices":[{"index":0,"delta":{"content":"ok"},"finish_reason":"stop"}]}"#), ("", "[DONE]")]);
    let srv = Servidor::subir(vec![
        Resposta::json(429, r#"{"error":{"message":"Rate limit reached"}}"#).com_cabecalho("retry-after", "0"),
        Resposta::json(503, r#"{"error":{"message":"busy"}}"#).com_cabecalho("retry-after", "0"),
        ok,
    ]);
    let o = online("repete", "xai", "xai-FALSA0123456789abcdefgh", &srv.url);
    let mut s = sessao("xai:grok-4.7", "oi");
    let (p, _c, _) = pedido(ex::Parametros::default());
    let r = gerar::gerar(&o, &registro("x"), "xai:grok-4.7", &mut s, &p, crate::config::NivelDetalhe::Nenhum).unwrap();
    assert_eq!(r.fim.texto, "ok");
    assert_eq!(srv.recebidos().len(), 3);
}

#[test]
fn erros_claros_sem_chave_na_mensagem() {
    let srv =
        Servidor::subir(vec![Resposta::json(401, &format!(r#"{{"error":{{"message":"Incorrect API key provided: {CHAVE_OPENAI}"}}}}"#))]);
    let o = online("erro401", "openai", CHAVE_OPENAI, &srv.url);
    let mut s = sessao("openai:gpt-6-luna", "oi");
    let (p, _c, _) = pedido(ex::Parametros::default());
    let f = gerar::gerar(&o, &registro("e"), "openai:gpt-6-luna", &mut s, &p, crate::config::NivelDetalhe::Nenhum).unwrap_err();
    assert_eq!((f.codigo, f.motivo.as_str()), (ex::CodigoErro::ProvedorOnline, "chave_invalida"));
    assert!(f.mensagem.starts_with("OpenAI") && !f.mensagem.contains("FALSA"), "{}", f.mensagem);
    assert_eq!(f.status().code(), tonic::Code::PermissionDenied);
    assert_eq!(srv.recebidos().len(), 1, "chave recusada não se repete");

    srv.trocar(vec![Resposta::json(404, r#"{"error":{"message":"model not found"}}"#)]);
    let f = gerar::gerar(
        &o,
        &registro("e2"),
        "openai:gpt-6-luna",
        &mut s,
        &pedido(ex::Parametros::default()).0,
        crate::config::NivelDetalhe::Nenhum,
    )
    .unwrap_err();
    assert_eq!(f.codigo, ex::CodigoErro::ModeloInexistente);

    srv.trocar(vec![Resposta::json(429, r#"{"error":{"type":"insufficient_quota","message":"quota"}}"#)]);
    let f = gerar::gerar(
        &o,
        &registro("e3"),
        "openai:gpt-6-luna",
        &mut s,
        &pedido(ex::Parametros::default()).0,
        crate::config::NivelDetalhe::Nenhum,
    )
    .unwrap_err();
    assert_eq!((f.motivo.as_str(), f.status().code()), ("cota", tonic::Code::ResourceExhausted));
}

#[test]
fn cancelar_e_revogar_cortam_o_fluxo() {
    let lento = || {
        Resposta::sse(&(0..100).map(|_| ("", r#"{"choices":[{"index":0,"delta":{"content":"x"}}]}"#)).collect::<Vec<_>>())
            .com_pausa(Duration::from_millis(50))
    };
    let srv = Servidor::subir(vec![lento()]);
    let o = Arc::new(online("cancelar", "zai", "zai-FALSA.0123456789abcdef", &srv.url));
    let mut s = sessao("zai:glm-5.4", "conte até 100");
    let (p, _c, cancelado) = pedido(ex::Parametros::default());
    let c2 = cancelado.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        c2.store(true, Ordering::Relaxed);
    });
    let t = Instant::now();
    let f = gerar::gerar(&o, &registro("c"), "zai:glm-5.4", &mut s, &p, crate::config::NivelDetalhe::Nenhum).unwrap_err();
    assert_eq!(f.codigo, ex::CodigoErro::Cancelado);
    assert!(t.elapsed() < Duration::from_secs(2), "{:?}", t.elapsed());

    // revogar no meio: para na hora, com o erro do consentimento
    let (p, _c, _) = pedido(ex::Parametros::default());
    let o2 = o.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        o2.revogar().unwrap();
    });
    let f = gerar::gerar(&o, &registro("c2"), "zai:glm-5.4", &mut s, &p, crate::config::NivelDetalhe::Nenhum).unwrap_err();
    assert_eq!(f.codigo, ex::CodigoErro::ConsentimentoOnline);
    // e o próximo nem sai daqui
    let antes = srv.recebidos().len();
    let f =
        gerar::gerar(&o, &registro("c3"), "zai:glm-5.4", &mut s, &pedido(ex::Parametros::default()).0, crate::config::NivelDetalhe::Nenhum)
            .unwrap_err();
    assert_eq!(f.codigo, ex::CodigoErro::ConsentimentoOnline);
    assert_eq!(srv.recebidos().len(), antes);
}

#[test]
fn lista_de_modelos_e_validar() {
    let srv = Servidor::subir(vec![Resposta::json(
        200,
        r#"{"data":[{"id":"claude-opus-5-5","display_name":"Claude Opus 5.5","type":"model"},{"id":"claude-haiku-5-5","display_name":"Claude Haiku 5.5"}],"has_more":false}"#,
    )]);
    let o = online("lista", "anthropic", CHAVE_ANTHROPIC, &srv.url);
    let l = o.listar(provedor("anthropic").unwrap(), true).unwrap();
    assert_eq!(l.len(), 2);
    assert_eq!(l[1].id, "claude-opus-5-5");
    assert_eq!(l[1].preco, (4.0, 20.0)); // da tabela dos recomendados
    let q = &srv.recebidos()[0];
    assert_eq!((q.metodo.as_str(), q.caminho.as_str()), ("GET", "/models?limit=1000"));
    assert!(o.validar("anthropic:claude-opus-5-5").is_ok());
    assert_eq!(o.validar("anthropic:claude-nao-existe").unwrap_err().codigo, ex::CodigoErro::ModeloInexistente);

    // OpenRouter: preço e modalidades vêm da lista
    let srv = Servidor::subir(vec![Resposta::json(
        200,
        r#"{"data":[{"id":"x/y","name":"X: Y","context_length":128000,"pricing":{"prompt":"0.000001","completion":"0.000002"},"architecture":{"input_modalities":["text","image"]}}]}"#,
    )]);
    let o = online("lista-or", "openrouter", "sk-or-v1-FALSA0123456789", &srv.url);
    let l = o.listar(provedor("openrouter").unwrap(), true).unwrap();
    assert_eq!((l[0].imagem, l[0].contexto), (Some(true), 128000));
    assert!((l[0].preco.0 - 1.0).abs() < 1e-9 && (l[0].preco.1 - 2.0).abs() < 1e-9);
    assert!(o.capacidades(&separar("openrouter:x/y").unwrap()).imagem);
}

// ─── medidas e depuração ─────────────────────────────────────────────────────────────────────────

/// O que o provedor informa vira medida; o que ele não informa fica sem valor (nunca zero). A exceção é o custo: com os tokens
/// informados e o preço na tabela, sai a conta, sempre rotulada "estimado"; faltando um dos dois, também fica sem valor.
#[test]
fn medidas_so_do_que_foi_informado() {
    let mut r = Resposta::sse(&[
        ("", r#"{"id":"resp-1","model":"gpt-6-luna-2026-11","choices":[{"index":0,"delta":{"content":"Olá"}}]}"#),
        ("", r#"{"choices":[{"index":0,"delta":{"content":", mundo"},"finish_reason":"stop"}]}"#),
        (
            "",
            r#"{"choices":[],"usage":{"prompt_tokens":40,"completion_tokens":30,"prompt_tokens_details":{"cached_tokens":8},"completion_tokens_details":{"reasoning_tokens":20}}}"#,
        ),
        ("", "[DONE]"),
    ])
    .com_pausa(Duration::from_millis(15))
    .com_cabecalho("x-request-id", "req-abc")
    .com_cabecalho("x-ratelimit-remaining-requests", "99")
    .com_cabecalho("x-ratelimit-remaining-tokens", "12345");
    let srv = Servidor::subir(vec![Resposta::json(503, r#"{"error":{"message":"busy"}}"#).com_cabecalho("retry-after", "0"), r.clone()]);
    let o = online("medidas", "openai", CHAVE_OPENAI, &srv.url);
    let mut s = sessao("openai:gpt-6-luna", "oi");
    let (p, _c, _) = pedido(ex::Parametros::default());
    let m = gerar::gerar(&o, &registro("m"), "openai:gpt-6-luna", &mut s, &p, crate::config::NivelDetalhe::Nenhum).unwrap();
    let m = m.fim.metricas.unwrap().online.unwrap();
    assert_eq!((m.tokens_entrada, m.tokens_saida, m.tokens_cache, m.tokens_raciocinio), (Some(40), Some(30), Some(8), Some(20)));
    assert_eq!((m.repeticoes, m.status_http, m.chamadas), (1, Some(200), 1));
    assert_eq!(m.modelo_pedido, "openai:gpt-6-luna");
    assert_eq!(m.modelo_respondeu.as_deref(), Some("gpt-6-luna-2026-11"));
    assert_eq!(m.id_no_provedor.as_deref(), Some("req-abc"));
    assert_eq!(m.limites.len(), 2, "{:?}", m.limites);
    // o provedor não informou o custo: 40 × US$ 0,10/M + 30 × US$ 0,50/M, e nunca como "informado"
    assert!((m.custo_usd.unwrap() - 19.0 / 1e6).abs() < 1e-12 && m.custo_origem == "estimado", "{:?} {}", m.custo_usd, m.custo_origem);
    // o raciocínio escondido (20 dos 30) não conta na velocidade
    let (ttft, v) = (m.ttft_ms.unwrap(), m.tokens_por_segundo.unwrap());
    assert!(ttft > 0.0 && ttft < m.total_ms);
    assert!((v - 10.0 / ((m.total_ms - ttft) / 1000.0)).abs() < 1.0, "{v}");

    // a chamada gravada: duas tentativas, com os tempos de rede, e a linha do tempo em ordem
    let c = &o.chamadas.listar(1)[0];
    assert_eq!((c.resultado.as_str(), c.tentativas.len(), c.tentativas[0].status), ("ok", 2, Some(503)));
    assert!(c.tentativas[0].tcp_ms.is_some() && c.tentativas[0].tls_ms.is_none(), "http local: TCP sem TLS");
    assert!(c.tentativas[1].enviado_ms.unwrap() <= c.tentativas[1].resposta_ms.unwrap());
    assert!(c.linha_do_tempo.windows(2).all(|w| w[0].ms <= w[1].ms));
    for n in ["DNS resolvido", "conexão TCP aberta", "pedido enviado", "resposta começou", "primeiro evento", "primeiro token", "fim"] {
        assert!(c.linha_do_tempo.iter().any(|x| x.nome.starts_with(n)), "falta \"{n}\": {:?}", c.linha_do_tempo);
    }
    let k = o.chamadas.abrir_uma(&c.id).unwrap().1.unwrap();
    assert_eq!((k.resposta.as_str(), k.eventos.len(), k.erros.len()), ("Olá, mundo", 4, 1));
    assert_eq!(k.pedido["messages"][1]["content"], "oi");
    // o corpo saiu inteiro e com o tamanho declarado (sem chunked)
    let q = &srv.recebidos()[1];
    assert_eq!(q.cabecalho("content-length").unwrap().parse::<usize>().unwrap(), q.corpo.len());

    // com os tokens, mas sem preço na tabela: sem custo
    srv.trocar(vec![r.clone()]);
    let mut novo = sessao("openai:modelo-sem-preco", "oi");
    let f = gerar::gerar(&o, &registro("m3"), "openai:modelo-sem-preco", &mut novo, &pedido(ex::Parametros::default()).0, crate::config::NivelDetalhe::Nenhum);
    let m = f.unwrap().fim.metricas.unwrap().online.unwrap();
    assert_eq!((m.tokens_entrada, m.custo_usd, m.custo_origem.as_str()), (Some(40), None, ""));

    // sem uso nenhum: tudo "não informado"
    r.linhas = vec![r#"data: {"choices":[{"index":0,"delta":{"content":"ok"},"finish_reason":"stop"}]}"#.into(), String::new(), "data: [DONE]".into(), String::new()];
    r.cabecalhos.truncate(1);
    srv.trocar(vec![r]);
    let f = gerar::gerar(&o, &registro("m2"), "openai:gpt-6-luna", &mut s, &pedido(ex::Parametros::default()).0, crate::config::NivelDetalhe::Nenhum);
    let m = f.unwrap().fim.metricas.unwrap().online.unwrap();
    assert_eq!((m.tokens_entrada, m.tokens_saida, m.tokens_cache, m.tokens_raciocinio), (None, None, None, None));
    assert_eq!((m.tokens_por_segundo, m.custo_usd, m.modelo_respondeu, m.id_no_provedor), (None, None, None, None));
    assert!(m.limites.is_empty());
}

/// Tudo o que há numa pasta, como texto.
fn conteudo_da_pasta(p: &std::path::Path) -> String {
    let mut t = String::new();
    for e in std::fs::read_dir(p).into_iter().flatten().flatten() {
        if e.path().is_dir() {
            t.push_str(&conteudo_da_pasta(&e.path()));
        } else {
            t.push_str(&String::from_utf8_lossy(&std::fs::read(e.path()).unwrap_or_default()));
        }
    }
    t
}

/// O pior caso: o provedor devolve a chave em TODO lugar (cabeçalho, corpo do erro, evento do fluxo, texto) — e a
/// pessoa a cola no prompt. Ela não aparece no disco, no registro, na chamada gravada nem no contrato gRPC.
#[test]
fn chave_devolvida_pelo_provedor_nao_vaza() {
    // sem prefixo conhecido: só sai por ser uma chave que o motor conhece
    const CHAVE: &str = "FALSAsemprefixo0123456789abcdefg";
    let eco = format!(r#"{{"choices":[{{"index":0,"delta":{{"content":"sua chave é {CHAVE}"}}}}]}}"#);
    let srv = Servidor::subir(vec![
        Resposta::json(503, &format!(r#"{{"error":{{"message":"falha com {CHAVE}"}}}}"#))
            .com_cabecalho("retry-after", "0")
            .com_cabecalho("x-api-key", CHAVE)
            .com_cabecalho("x-eco", &format!("Bearer {CHAVE}")),
        Resposta::sse(&[("", &eco), ("", "[DONE]")]).com_cabecalho("set-cookie", &format!("s={CHAVE}")),
    ]);
    let dir = pasta("vaza");
    let o = Online::abrir(&dir);
    o.aceitar(VERSAO_TEXTO, "teste").unwrap();
    o.gravar_chave("zai", CHAVE).unwrap();
    o.gravar_url("zai", &srv.url).unwrap();
    let reg = Registro::novo(dir.clone());
    let mut s = sessao("zai:glm-5.4", &format!("minha chave é {CHAVE}"));
    let (p, _c, _) = pedido(ex::Parametros::default());
    let r = gerar::gerar(&o, &reg, "zai:glm-5.4", &mut s, &p, crate::config::NivelDetalhe::Depuracao).unwrap();
    // chegou ao provedor (é a autenticação)…
    assert_eq!(srv.recebidos()[0].cabecalho("authorization"), Some(format!("Bearer {CHAVE}").as_str()));
    // …e a mais ninguém
    let c = o.chamadas.listar(1).remove(0);
    let (c2, k) = o.chamadas.abrir_uma(&c.id).unwrap();
    let k = k.expect("com conteúdo");
    assert!(k.resposta.contains("sua chave é ***") && k.pedido.to_string().contains("minha chave é ***"));
    assert!(c.cabecalhos_pedido.iter().any(|(n, v)| n == "authorization" && v == "***"));
    assert!(c.tentativas[0].cabecalhos.iter().any(|(n, v)| n == "x-api-key" && v == "***"));
    let tudo = [
        conteudo_da_pasta(&dir),
        serde_json::to_string(&(&c, &c2, &k)).unwrap(),
        serde_json::to_string(&reg.historico(0).0).unwrap(),
        format!("{:?}", c.medidas.para_ex()),
        String::from_utf8_lossy(&r.fim.metricas.unwrap().online.unwrap().encode_to_vec()).into_owned(),
    ]
    .join("\n");
    assert!(tudo.contains("falha com ***"), "o erro continua lá, sem a chave");
    assert!(!tudo.contains(CHAVE) && !tudo.contains("semprefixo0123"));
}

/// Com o conteúdo desligado, nada do que foi dito fica no disco — só as medidas.
#[test]
fn conteudo_desligado_guarda_so_medidas() {
    let srv = Servidor::subir(vec![Resposta::sse(&[("", r#"{"choices":[{"index":0,"delta":{"content":"RESPOSTA-X"}}]}"#), ("", "[DONE]")])]);
    let dir = pasta("sem-conteudo");
    let o = Online::abrir(&dir);
    o.aceitar(VERSAO_TEXTO, "teste").unwrap();
    o.gravar_chave("xai", "xai-FALSA0123456789").unwrap();
    o.gravar_url("xai", &srv.url).unwrap();
    o.gravar_retencao(chamadas::Retencao { conteudo: false, ..Default::default() }).unwrap();
    assert!(!Online::abrir(&dir).chamadas.guarda_conteudo(), "a opção sobrevive a reabrir");
    assert!(o.gravar_retencao(chamadas::Retencao { dias: 0, ..Default::default() }).is_err());
    let mut s = sessao("xai:grok-4.7", "PERGUNTA-X");
    let (p, _c, _) = pedido(ex::Parametros::default());
    gerar::gerar(&o, &registro("sc"), "xai:grok-4.7", &mut s, &p, crate::config::NivelDetalhe::Nenhum).unwrap();
    let disco = conteudo_da_pasta(&dir);
    assert!(!disco.contains("PERGUNTA-X") && !disco.contains("RESPOSTA-X"));
    let c = &o.chamadas.listar(1)[0];
    assert!(!c.tem_conteudo && c.medidas.ttft_ms.is_some() && !c.linha_do_tempo.is_empty());
}
