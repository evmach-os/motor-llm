//! Uma sessão de um modelo que NÃO é o padrão, com o pedido chegando enquanto ela ainda abre (o modelo
//! carregando): o pedido tem que rodar no modelo da sessão.
//!
//! O defeito que isto pega: com a sessão ocupada, a busca da instância caía na primeira da lista (o modelo
//! padrão) — o pedido rodava no modelo errado, com o KV do outro, e saía lixo. Com o modelo padrão (todos os
//! testes e telas até a busca do Hugging Face) dava certo por acaso.
//!
//! Qwen3.5 0,8B (padrão) e 4B na CPU (`MOTOR_MODELOS`, padrão `../portable/dados/modelos`); sem eles, pula.

#[path = "../../motor/tests/comum/pular.rs"]
mod pular;

use nucleo::config::{Config, ConfigModelo, Dados, Residencia};
use protocolo::externo as ex;
use protocolo::externo::motor_client::MotorClient;
use std::path::PathBuf;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_stream::StreamExt;
use tokio_stream::wrappers::UnboundedReceiverStream;
use tonic::transport::Endpoint;

const PADRAO: &str = "Qwen3.5-0.8B";
const OUTRO: &str = "Qwen3.5-4B";

fn modelos() -> PathBuf {
    std::env::var("MOTOR_MODELOS").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../portable/dados/modelos"))
}

fn texto(t: &str) -> ex::Parte {
    ex::Parte { tipo: Some(ex::parte::Tipo::Texto(t.into())) }
}

fn guloso() -> Option<ex::Parametros> {
    Some(ex::Parametros { max_tokens: Some(24), temperatura: Some(0.0), pensar: Some(false), ..Default::default() })
}

async fn pedido_vai_para_o_modelo_da_sessao() {
    nucleo::preparar_processo();
    let dados = std::env::temp_dir().join(format!("motor-llm-sessao-modelo-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dados);
    let dados = Dados::resolver(Some(dados)).unwrap();
    let mut cfg = Config { pasta_modelos: modelos().canonicalize().unwrap().to_string_lossy().into(), modelo_padrao: PADRAO.into(), ..Config::default() };
    cfg.modelos.clear();
    for m in [PADRAO, OUTRO] {
        cfg.modelos.insert(m.into(), ConfigModelo { dispositivo: "cpu".into(), residencia: Residencia::Ram, pre_carregar: false, ..ConfigModelo::default() });
    }
    dados.gravar_config(&cfg).unwrap();
    let n = nucleo::Nucleo::iniciar(dados).unwrap();
    let acessos = nucleo::transporte::abrir(n.clone(), "127.0.0.1:0", "").await.unwrap();
    let mut c = MotorClient::new(Endpoint::from_shared(format!("http://{}", acessos.tcp.unwrap())).unwrap().connect().await.unwrap());

    // 1) o modelo padrão primeiro (é a primeira instância da lista)
    let mut f = c
        .gerar(ex::PedidoGerar { mensagens: vec![ex::Mensagem { papel: "user".into(), partes: vec![texto("Diga oi.")] }], parametros: guloso(), ..Default::default() })
        .await
        .unwrap()
        .into_inner();
    while let Some(ev) = f.next().await {
        if matches!(ev.unwrap().tipo, Some(ex::evento_geracao::Tipo::Fim(_))) {
            break;
        }
    }

    // 2) sessão no OUTRO modelo e o pedido logo em seguida, com ela ainda abrindo (o 4B carregando)
    let (tx, rx) = mpsc::unbounded_channel::<ex::DoCliente>();
    let mut canal = c.canal(UnboundedReceiverStream::new(rx)).await.unwrap().into_inner();
    let mandar = |m: ex::do_cliente::Conteudo| tx.send(ex::DoCliente { conteudo: Some(m) }).unwrap();
    mandar(ex::do_cliente::Conteudo::AbrirSessao(ex::AbrirSessao {
        pedido_id: "abrir".into(),
        sessao_id: "s".into(),
        modelo: OUTRO.into(),
        parametros: guloso(),
        ..Default::default()
    }));
    // a sessão fica travada enquanto o modelo carrega: é aí que o pedido chega (como no painel, que manda a
    // pergunta logo depois de abrir a conversa)
    for _ in 0..600 {
        if n.listar_modelos().iter().any(|m| m.nome == OUTRO && m.situacao == ex::Situacao::Carregando as i32) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    mandar(ex::do_cliente::Conteudo::Gerar(ex::Gerar {
        pedido_id: "pergunta".into(),
        sessao_id: "s".into(),
        partes: vec![texto("Qual é a capital do Brasil?")],
        ..Default::default()
    }));
    let fim = loop {
        let m = tokio::time::timeout(Duration::from_secs(600), canal.next()).await.expect("sem resposta em 10 min").unwrap().unwrap();
        match m.conteudo.unwrap() {
            ex::do_motor::Conteudo::Fim(f) if f.pedido_id == "pergunta" => break f,
            ex::do_motor::Conteudo::Erro(e) => panic!("erro: {e:?}"),
            _ => {}
        }
    };
    let (itens, _) = n.comp.registro.historico(0);
    let pedido = itens.iter().find(|x| x["tipo"] == "pedido" && x["pedido_id"] == "pergunta").expect("evento do pedido no registro");
    println!("rodou em {} · {:?}", pedido["modelo"], fim.texto);
    assert_eq!(pedido["modelo"], format!("{OUTRO}@cpu"), "o pedido rodou fora do modelo da sessão");
    assert!(fim.texto.contains("Bras"), "resposta: {:?}", fim.texto);
}

/// O que falta nesta máquina para estes testes.
fn falta() -> Option<String> {
    [PADRAO, OUTRO].iter().find_map(|m| pular::falta_modelo(&modelos().join(m)))
}

/// Roda um teste assíncrono até o fim (o que o `#[tokio::test]` faria).
fn bloquear(f: impl Future<Output = ()>) {
    tokio::runtime::Builder::new_multi_thread().worker_threads(4).enable_all().build().unwrap().block_on(f)
}

fn main() -> std::process::ExitCode {
    pular::rodar(vec![
        pular::teste("pedido_vai_para_o_modelo_da_sessao", falta, || bloquear(pedido_vai_para_o_modelo_da_sessao())),
    ])
}
