//! Saída estruturada pelo contrato, com o Gemma 4 na GPU:
//! 1. **JSON por esquema**: 100 respostas com temperatura 1 e sementes diferentes — todas JSON válido para o
//!    esquema (tipos, faixa, enum, obrigatórios, sem campo a mais); esquema inválido → `ESQUEMA_INVALIDO`;
//! 2. **chamada de ferramenta**: o modelo pede `clima` com os argumentos certos (`Fim` com motivo
//!    `ferramenta` + `ChamadaFerramenta`), o cliente devolve o resultado e a resposta final usa esse resultado.
//!
//! Precisa do Gemma 4 E2B (ou do modelo em `MOTOR_MODELO_ESTRUTURADO`; sem ferramentas no template, só o JSON) em `MOTOR_MODELOS` (padrão `../portable/dados/modelos`) e de uma placa NVIDIA.

#[path = "../../motor/tests/comum/pular.rs"]
mod pular;

use nucleo::config::{Config, ConfigModelo, Dados, Residencia};
use protocolo::externo as ex;
use protocolo::externo::motor_client::MotorClient;
use serde_json::Value;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
use tokio_stream::StreamExt;
use tokio_stream::wrappers::UnboundedReceiverStream;
use tonic::transport::Endpoint;

const GEMMA: &str = "gemma-4-E2B-it";

/// O modelo testado: o Gemma 4 E2B, ou a pasta em `MOTOR_MODELO_ESTRUTURADO` (para conferir um modelo novo).
fn modelo() -> String {
    std::env::var("MOTOR_MODELO_ESTRUTURADO").unwrap_or_else(|_| GEMMA.into())
}

fn modelos() -> PathBuf {
    std::env::var("MOTOR_MODELOS").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../portable/dados/modelos"))
}

fn texto(t: &str) -> ex::Parte {
    ex::Parte { tipo: Some(ex::parte::Tipo::Texto(t.into())) }
}

const ESQUEMA: &str = r#"{
  "type": "object",
  "properties": {
    "nome": { "type": "string", "minLength": 2, "maxLength": 40 },
    "idade": { "type": "integer", "minimum": 0, "maximum": 120 },
    "cores": { "type": "array", "items": { "type": "string", "enum": ["vermelho", "verde", "azul"] }, "minItems": 1, "maxItems": 3 },
    "ativo": { "type": "boolean" }
  },
  "required": ["nome", "idade", "cores", "ativo"],
  "additionalProperties": false
}"#;

/// Confere a resposta contra o ESQUEMA (sem biblioteca: as regras dele são poucas).
fn conferir(t: &str) -> Result<(), String> {
    let v: Value = serde_json::from_str(t).map_err(|e| format!("não é JSON ({e})"))?;
    let o = v.as_object().ok_or("não é objeto")?;
    let mut chaves: Vec<&str> = o.keys().map(String::as_str).collect();
    chaves.sort_unstable();
    if chaves != ["ativo", "cores", "idade", "nome"] {
        return Err(format!("campos {chaves:?}"));
    }
    let nome = o["nome"].as_str().ok_or("nome não é texto")?;
    if !(2..=40).contains(&nome.chars().count()) {
        return Err(format!("nome com {} caracteres", nome.chars().count()));
    }
    // JSON Schema: inteiro é número sem parte fracionária (`-0` vale, e é igual a 0)
    let idade = o["idade"].as_f64().filter(|x| x.fract() == 0.0).ok_or("idade não é inteiro")?;
    if !(0.0..=120.0).contains(&idade) {
        return Err(format!("idade {idade}"));
    }
    let cores = o["cores"].as_array().ok_or("cores não é lista")?;
    if !(1..=3).contains(&cores.len()) || !cores.iter().all(|c| matches!(c.as_str(), Some("vermelho" | "verde" | "azul"))) {
        return Err(format!("cores {cores:?}"));
    }
    o["ativo"].as_bool().ok_or("ativo não é booleano")?;
    Ok(())
}

async fn avulsa(c: &mut MotorClient<tonic::transport::Channel>, pergunta: &str, parametros: ex::Parametros) -> Result<ex::Fim, ex::Erro> {
    let mut f = c
        .gerar(ex::PedidoGerar { modelo: modelo(), mensagens: vec![ex::Mensagem { papel: "user".into(), partes: vec![texto(pergunta)] }], parametros: Some(parametros), ..Default::default() })
        .await
        .unwrap()
        .into_inner();
    while let Some(ev) = f.next().await {
        match ev.unwrap().tipo {
            Some(ex::evento_geracao::Tipo::Fim(fim)) => return Ok(fim),
            Some(ex::evento_geracao::Tipo::Erro(e)) => return Err(e),
            _ => {}
        }
    }
    panic!("fluxo terminou sem fim")
}

async fn saida_estruturada() {
    nucleo::preparar_processo();
    let dados = std::env::temp_dir().join(format!("motor-llm-estruturado-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dados);
    let dados = Dados::resolver(Some(dados)).unwrap();
    let mut cfg = Config { pasta_modelos: modelos().canonicalize().unwrap().to_string_lossy().into(), modelo_padrao: modelo(), ..Config::default() };
    cfg.modelos.clear();
    cfg.modelos.insert(modelo(), ConfigModelo { dispositivo: "gpu:0".into(), residencia: Residencia::Vram, pre_carregar: false, ..ConfigModelo::default() });
    dados.gravar_config(&cfg).unwrap();
    let n = nucleo::Nucleo::iniciar(dados).unwrap();
    let acessos = nucleo::transporte::abrir(n.clone(), "127.0.0.1:0", "").await.unwrap();
    let mut c = MotorClient::new(Endpoint::from_shared(format!("http://{}", acessos.tcp.unwrap())).unwrap().connect().await.unwrap());
    let g = c.modelos(ex::Vazio {}).await.unwrap().into_inner().modelos.into_iter().find(|m| m.nome == modelo()).unwrap();
    let capacidades = g.capacidades.unwrap();
    assert!(capacidades.json, "capacidade json anunciada");

    // ── 1) JSON por esquema ──
    // aquece (carrega o modelo) para o TTFT do 1º pedido com esquema medir só a montagem do analisador
    avulsa(&mut c, "oi", ex::Parametros { max_tokens: Some(2), temperatura: Some(0.0), ..Default::default() }).await.unwrap();
    let par = |semente: u64| ex::Parametros { max_tokens: Some(120), temperatura: Some(1.0), semente: Some(semente), esquema_json: ESQUEMA.into(), ..Default::default() };
    let t = Instant::now();
    let (mut tokens, mut decode_s, mut primeiro) = (0u32, 0.0f64, None);
    let total: u64 = std::env::var("MOTOR_TESTE_JSON_N").ok().and_then(|v| v.parse().ok()).unwrap_or(100);
    for i in 0..total {
        let pergunta = ["Invente uma pessoa.", "Crie um personagem de jogo.", "Descreva um vizinho imaginário.", "Quem é a pessoa mais velha que você imagina?", "Um bebê recém-nascido."][i as usize % 5];
        let fim = avulsa(&mut c, pergunta, par(i + 1)).await.unwrap_or_else(|e| panic!("pedido {i}: {e:?}"));
        if let Err(e) = conferir(&fim.texto) {
            panic!("resposta {i} fora do esquema ({e}): {:?}", fim.texto);
        }
        let m = fim.metricas.unwrap();
        tokens += m.tokens_gerados;
        decode_s += m.decode_ms / 1000.0;
        primeiro.get_or_insert(m.ttft_ms);
        if i < 3 {
            println!("{i}: {}", fim.texto);
        }
    }
    // a mesma geração sem esquema, para comparar a velocidade (o modelo já aquecido)
    let livre = avulsa(&mut c, "Invente uma pessoa e descreva em JSON com nome, idade, cores e ativo.", ex::Parametros { max_tokens: Some(60), temperatura: Some(1.0), semente: Some(1), ..Default::default() }).await.unwrap();
    let lm = livre.metricas.unwrap();
    println!(
        "{total}/{total} válidas em {:.1?} · decode com esquema {:.0} tok/s × livre {:.0} tok/s · TTFT do 1º (monta o analisador) {:.0} ms",
        t.elapsed(),
        f64::from(tokens) / decode_s,
        lm.decode_tok_s,
        primeiro.unwrap()
    );
    let e = avulsa(&mut c, "oi", ex::Parametros { esquema_json: "{isto não é json".into(), ..Default::default() }).await.unwrap_err();
    assert_eq!(e.codigo, ex::CodigoErro::EsquemaInvalido as i32, "{e:?}");

    // ── 2) chamada de ferramenta: pedido → chamada → resultado → resposta ──
    if !capacidades.ferramentas {
        println!("{} não anuncia ferramentas: só o JSON", modelo());
        return;
    }
    let clima = ex::Ferramenta {
        nome: "clima".into(),
        descricao: "Consulta o tempo agora numa cidade.".into(),
        parametros_json: r#"{"type":"object","properties":{"cidade":{"type":"string","description":"nome da cidade"}},"required":["cidade"]}"#.into(),
    };
    let (tx, rx) = mpsc::unbounded_channel::<ex::DoCliente>();
    let mut canal = c.canal(UnboundedReceiverStream::new(rx)).await.unwrap().into_inner();
    let mandar = |m: ex::do_cliente::Conteudo| tx.send(ex::DoCliente { conteudo: Some(m) }).unwrap();
    let parametros = Some(ex::Parametros { max_tokens: Some(80), temperatura: Some(0.0), ..Default::default() });
    mandar(ex::do_cliente::Conteudo::AbrirSessao(ex::AbrirSessao { pedido_id: "a".into(), sessao_id: "agente".into(), ferramentas: vec![clima], parametros, ..Default::default() }));
    mandar(ex::do_cliente::Conteudo::Gerar(ex::Gerar { pedido_id: "g1".into(), sessao_id: "agente".into(), partes: vec![texto("Como está o tempo em Curitiba agora?")], ..Default::default() }));
    let mut proximo = async || loop {
        let m = tokio::time::timeout(Duration::from_secs(120), canal.next()).await.expect("motor respondeu").unwrap().unwrap();
        match m.conteudo.unwrap() {
            ex::do_motor::Conteudo::Erro(e) => panic!("erro: {e:?}"),
            ex::do_motor::Conteudo::SessaoAberta(_)
            | ex::do_motor::Conteudo::EstadoModelo(_)
            | ex::do_motor::Conteudo::Delta(_)
            | ex::do_motor::Conteudo::BemVindo(_)
            | ex::do_motor::Conteudo::PosicaoFila(_) => {}
            outro => return outro,
        }
    };
    let ch = match proximo().await {
        ex::do_motor::Conteudo::ChamadaFerramenta(ch) => ch,
        outro => panic!("esperava a chamada da ferramenta, veio {outro:?}"),
    };
    println!("chamada: {} {}", ch.nome, ch.argumentos_json);
    assert_eq!(ch.nome, "clima");
    let args: Value = serde_json::from_str(&ch.argumentos_json).unwrap();
    assert!(args["cidade"].as_str().is_some_and(|c| c.contains("Curitiba")), "argumentos: {args}");
    let ex::do_motor::Conteudo::Fim(f) = proximo().await else { panic!("esperava o fim do turno da chamada") };
    assert_eq!(f.motivo, "ferramenta");
    assert_eq!(f.chamadas.len(), 1);
    let resultado = ex::ResultadoFerramenta { chamada_id: ch.chamada_id.clone(), nome: ch.nome.clone(), conteudo: r#"{"temperatura_c": 13, "condicao": "garoa"}"#.into() };
    mandar(ex::do_cliente::Conteudo::Gerar(ex::Gerar {
        pedido_id: "g2".into(),
        sessao_id: "agente".into(),
        partes: vec![ex::Parte { tipo: Some(ex::parte::Tipo::ResultadoFerramenta(resultado)) }],
        ..Default::default()
    }));
    let ex::do_motor::Conteudo::Fim(f) = proximo().await else { panic!("esperava a resposta final") };
    println!("resposta: {:?} · {:?}", f.texto, f.metricas.as_ref().map(|m| (m.tokens_reusados, m.tokens_prompt)));
    assert_eq!(f.motivo, "fim");
    assert!(f.texto.contains("13") && f.texto.to_lowercase().contains("garoa"), "usa o resultado da ferramenta: {:?}", f.texto);
}

/// O que falta nesta máquina para estes testes.
fn falta() -> Option<String> {
    pular::falta_placa().or_else(|| pular::falta_modelo(&modelos().join(modelo())))
}

/// Roda um teste assíncrono até o fim (o que o `#[tokio::test]` faria).
fn bloquear(f: impl Future<Output = ()>) {
    tokio::runtime::Builder::new_multi_thread().worker_threads(4).enable_all().build().unwrap().block_on(f)
}

fn main() -> std::process::ExitCode {
    pular::rodar(vec![
        pular::teste("saida_estruturada", falta, || bloquear(saida_estruturada())),
    ])
}
