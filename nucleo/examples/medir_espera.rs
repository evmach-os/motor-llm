//! Quanto o 1º pedido depois de um tempo parado perde: o mesmo pedido (guloso, 64 tokens), repetido depois de
//! `--espera` segundos sem nada. Com "manter a placa acordada" ligado no app, a placa não cai para o modo de
//! economia entre os pedidos. Conecta no app que está rodando (pipe).
//!
//!   cargo run --release -p nucleo --example medir_espera -- [--espera 20] [--vezes 3] [--pipe \\.\pipe\motor-llm]

use protocolo::externo as ex;
use protocolo::externo::motor_client::MotorClient;
use std::time::Duration;
use tokio_stream::StreamExt;
use tonic::transport::Endpoint;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let valor = |nome: &str| args.iter().position(|a| a == nome).and_then(|i| args.get(i + 1)).cloned();
    let espera: u64 = valor("--espera").and_then(|v| v.parse().ok()).unwrap_or(20);
    let vezes: usize = valor("--vezes").and_then(|v| v.parse().ok()).unwrap_or(3);
    let pipe = valor("--pipe").unwrap_or_else(|| r"\\.\pipe\motor-llm".into());
    let canal = Endpoint::from_static("http://motor-llm.pipe")
        .connect_with_connector(tower::service_fn(move |_| {
            let caminho = pipe.clone();
            async move { Ok::<_, std::io::Error>(hyper_util::rt::TokioIo::new(tokio::net::windows::named_pipe::ClientOptions::new().open(&caminho)?)) }
        }))
        .await?;
    let mut c = MotorClient::new(canal);
    let pedido = || ex::PedidoGerar {
        mensagens: vec![ex::Mensagem { papel: "user".into(), partes: vec![ex::Parte { tipo: Some(ex::parte::Tipo::Texto("Conte de 1 a 40, separando por vírgula.".into())) }] }],
        parametros: Some(ex::Parametros { max_tokens: Some(64), temperatura: Some(0.0), detalhe: Some(ex::Detalhe::Nenhum as i32), ..Default::default() }),
        ..Default::default()
    };
    for i in 0..=vezes {
        if i > 0 {
            tokio::time::sleep(Duration::from_secs(espera)).await;
        }
        let mut f = c.gerar(pedido()).await?.into_inner();
        while let Some(ev) = f.next().await {
            if let Some(ex::evento_geracao::Tipo::Fim(fim)) = ev?.tipo {
                let m = fim.metricas.unwrap_or_default();
                println!("{} TTFT {:.0} ms · decode {:.1} tok/s ({} tokens)", if i == 0 { "aquecido      " } else { "depois da espera" }, m.ttft_ms, m.decode_tok_s, m.tokens_gerados);
            }
        }
    }
    Ok(())
}
