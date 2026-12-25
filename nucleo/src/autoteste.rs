//! O motor chamando o próprio gRPC (pipe e TCP), como um cliente de fora faria: a tela Conexões usa para
//! provar que a porta de entrada está funcionando.

use protocolo::externo as ex;
use protocolo::externo::motor_client::MotorClient;
use serde_json::{Value, json};
use std::time::Instant;
use tonic::transport::{Channel, Endpoint};

async fn saude(canal: Channel) -> Value {
    let mut c = MotorClient::new(canal);
    // a 1ª chamada abre a conexão HTTP/2; a 2ª mede só a ida e volta
    let _ = c.saude(ex::Vazio {}).await;
    let t = Instant::now();
    match c.saude(ex::Vazio {}).await {
        Ok(r) => json!({ "ok": true, "ms": t.elapsed().as_secs_f64() * 1000.0, "versao_protocolo": r.into_inner().versao_protocolo }),
        Err(e) => json!({ "ok": false, "erro": e.message() }),
    }
}

pub async fn tcp(endereco: &str) -> Value {
    match Endpoint::from_shared(format!("http://{endereco}")) {
        Ok(e) => match e.connect().await {
            Ok(c) => saude(c).await,
            Err(e) => json!({ "ok": false, "erro": e.to_string() }),
        },
        Err(e) => json!({ "ok": false, "erro": e.to_string() }),
    }
}

pub async fn pipe(caminho: &str) -> Value {
    #[cfg(windows)]
    {
        let caminho = caminho.to_string();
        let r = Endpoint::from_static("http://motor-llm.pipe")
            .connect_with_connector(tower::service_fn(move |_| {
                let caminho = caminho.clone();
                async move {
                    let p = tokio::net::windows::named_pipe::ClientOptions::new().open(&caminho)?;
                    Ok::<_, std::io::Error>(hyper_util::rt::TokioIo::new(p))
                }
            }))
            .await;
        match r {
            Ok(c) => saude(c).await,
            Err(e) => json!({ "ok": false, "erro": e.to_string() }),
        }
    }
    #[cfg(not(windows))]
    {
        let _ = caminho;
        json!({ "ok": false, "erro": "named pipe só no Windows" })
    }
}
