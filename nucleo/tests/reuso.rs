//! Reuso do KV (D2), critério do plano: uma conversa de 5 turnos numa sessão (cada turno processa só o que é
//! novo) dá EXATAMENTE as mesmas respostas (temperatura 0) que refazer a conversa inteira do zero a cada turno
//! (pergunta avulsa com o histórico), e com o 1º token mais rápido.
//!
//! Gemma 4 E2B na GPU (`MOTOR_MODELOS`, padrão `../portable/dados/modelos`); sem placa ou sem modelo, pula.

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

const GEMMA: &str = "gemma-4-E2B-it";
const SYSTEM: &str = "Você é um guia turístico do Brasil. Responda em uma frase curta.";
const TURNOS: [&str; 5] = [
    "Qual é a capital do Brasil?",
    "E qual é a maior cidade?",
    "Cite uma praia famosa dessa cidade.",
    "Qual é o prato típico de lá?",
    "Resuma em uma frase o que conversamos.",
];

fn modelos() -> PathBuf {
    std::env::var("MOTOR_MODELOS").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../portable/dados/modelos"))
}

fn texto(t: &str) -> ex::Parte {
    ex::Parte { tipo: Some(ex::parte::Tipo::Texto(t.into())) }
}

fn guloso() -> Option<ex::Parametros> {
    Some(ex::Parametros { max_tokens: Some(48), temperatura: Some(0.0), ..Default::default() })
}

async fn cinco_turnos_com_e_sem_reuso() {
    nucleo::preparar_processo();
    let dados = std::env::temp_dir().join(format!("motor-llm-reuso-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dados);
    let dados = Dados::resolver(Some(dados)).unwrap();
    let mut cfg = Config { pasta_modelos: modelos().canonicalize().unwrap().to_string_lossy().into(), modelo_padrao: GEMMA.into(), ..Config::default() };
    cfg.modelos.clear();
    cfg.modelos.insert(GEMMA.into(), ConfigModelo { dispositivo: "gpu:0".into(), residencia: Residencia::Vram, pre_carregar: false, ..ConfigModelo::default() });
    dados.gravar_config(&cfg).unwrap();
    let n = nucleo::Nucleo::iniciar(dados).unwrap();
    let acessos = nucleo::transporte::abrir(n.clone(), "127.0.0.1:0", "").await.unwrap();
    let mut c = MotorClient::new(Endpoint::from_shared(format!("http://{}", acessos.tcp.unwrap())).unwrap().connect().await.unwrap());

    // a conversa na sessão (com reuso)
    let (tx, rx) = mpsc::unbounded_channel::<ex::DoCliente>();
    let mut canal = c.canal(UnboundedReceiverStream::new(rx)).await.unwrap().into_inner();
    let mandar = |m: ex::do_cliente::Conteudo| tx.send(ex::DoCliente { conteudo: Some(m) }).unwrap();
    mandar(ex::do_cliente::Conteudo::AbrirSessao(ex::AbrirSessao { pedido_id: "a".into(), sessao_id: "guia".into(), system: SYSTEM.into(), parametros: guloso(), ..Default::default() }));
    let mut com_reuso: Vec<ex::Fim> = Vec::new();
    for (i, pergunta) in TURNOS.iter().enumerate() {
        mandar(ex::do_cliente::Conteudo::Gerar(ex::Gerar { pedido_id: format!("t{i}"), sessao_id: "guia".into(), partes: vec![texto(pergunta)], ..Default::default() }));
        loop {
            let m = tokio::time::timeout(Duration::from_secs(300), canal.next()).await.unwrap().unwrap().unwrap();
            match m.conteudo.unwrap() {
                ex::do_motor::Conteudo::Fim(f) => {
                    com_reuso.push(f);
                    break;
                }
                ex::do_motor::Conteudo::Erro(e) => panic!("erro: {e:?}"),
                _ => {}
            }
        }
    }

    // a mesma conversa do zero a cada turno (avulsa com o histórico; nada reaproveitado)
    let mut historico: Vec<ex::Mensagem> = Vec::new();
    let mut linhas = Vec::new();
    let mut ttft_do_zero = Vec::new();
    for (i, pergunta) in TURNOS.iter().enumerate() {
        historico.push(ex::Mensagem { papel: "user".into(), partes: vec![texto(pergunta)] });
        let mut f = c.gerar(ex::PedidoGerar { modelo: GEMMA.into(), system: SYSTEM.into(), mensagens: historico.clone(), parametros: guloso(), ..Default::default() }).await.unwrap().into_inner();
        let mut fim = None;
        while let Some(ev) = f.next().await {
            if let Some(ex::evento_geracao::Tipo::Fim(x)) = ev.unwrap().tipo {
                fim = Some(x);
            }
        }
        let do_zero = fim.expect("fim");
        let s = &com_reuso[i];
        let (ms, mz) = (s.metricas.clone().unwrap(), do_zero.metricas.clone().unwrap());
        ttft_do_zero.push(mz.ttft_ms);
        linhas.push(format!(
            "turno {}: reuso {}/{} tokens, 1º token {:.0} ms × do zero {:.0} ms · {:?}",
            i + 1,
            ms.tokens_reusados,
            ms.tokens_prompt,
            ms.ttft_ms,
            mz.ttft_ms,
            s.texto
        ));
        assert_eq!(s.texto, do_zero.texto, "turno {}: com reuso e do zero dão a mesma resposta", i + 1);
        assert_eq!(ms.tokens_prompt, mz.tokens_prompt, "turno {}: o mesmo prompt", i + 1);
        if i > 0 {
            assert!(ms.tokens_reusados > mz.tokens_reusados, "turno {}: a sessão reaproveita", i + 1);
        }
        historico.push(ex::Mensagem { papel: "assistant".into(), partes: vec![texto(&do_zero.texto)] });
    }
    for l in &linhas {
        println!("{l}");
    }
    // 1º token: turnos 2 a 5 (no 1º, os dois processam o prompt inteiro)
    let media = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
    let com: Vec<f64> = com_reuso[1..].iter().map(|f| f.metricas.as_ref().unwrap().ttft_ms).collect();
    let (a, b) = (media(&com), media(&ttft_do_zero[1..]));
    println!("1º token médio (turnos 2–5): com reuso {a:.0} ms × do zero {b:.0} ms");
    assert!(a < b, "o reuso deixa o 1º token mais rápido ({a:.0} × {b:.0} ms)");
}

/// O que falta nesta máquina para estes testes.
fn falta() -> Option<String> {
    pular::falta_placa().or_else(|| pular::falta_modelo(&modelos().join(GEMMA)))
}

/// Roda um teste assíncrono até o fim (o que o `#[tokio::test]` faria).
fn bloquear(f: impl Future<Output = ()>) {
    tokio::runtime::Builder::new_multi_thread().worker_threads(4).enable_all().build().unwrap().block_on(f)
}

fn main() -> std::process::ExitCode {
    pular::rodar(vec![
        pular::teste("cinco_turnos_com_e_sem_reuso", falta, || bloquear(cinco_turnos_com_e_sem_reuso())),
    ])
}
