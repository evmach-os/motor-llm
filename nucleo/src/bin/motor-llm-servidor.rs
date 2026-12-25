//! O motor sem janela: núcleo + gRPC externo + API do painel. Para testes e para rodar sem tela.
//!
//!   motor-llm-servidor [--dados <pasta>] [--porta-painel <n>] [--tcp 127.0.0.1:47950] [--pipe motor-llm]

use nucleo::config::Dados;
use std::path::PathBuf;

fn main() -> anyhow::Result<()> {
    nucleo::preparar_processo();
    tokio::runtime::Builder::new_multi_thread().enable_all().build()?.block_on(principal())
}

async fn principal() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let opcao = |nome: &str| args.windows(2).find(|w| w[0] == nome).map(|w| w[1].clone());
    let dados = Dados::resolver(opcao("--dados").map(PathBuf::from))?;
    let nucleo = nucleo::Nucleo::iniciar(dados)?;
    let cfg = nucleo.config();
    let tcp = opcao("--tcp").unwrap_or(cfg.tcp.clone());
    let pipe = opcao("--pipe").unwrap_or(cfg.pipe.clone());
    let acessos = nucleo::transporte::abrir(nucleo.clone(), &tcp, &pipe).await?;
    *nucleo.acessos.lock().unwrap() = serde_json::json!({ "tcp": acessos.tcp.map(|a| a.to_string()), "pipe": acessos.pipe });
    let http = nucleo::compativel::abrir(nucleo.clone(), &opcao("--http").unwrap_or(cfg.http.clone())).await;
    if let Err(e) = &http {
        nucleo.avisos.lock().unwrap().push(format!("a API para o VS Code está fora do ar: {e}"));
    }
    let http = http.ok().flatten();
    nucleo.anunciar_http(http.as_ref());
    let porta: u16 = opcao("--porta-painel").and_then(|p| p.parse().ok()).unwrap_or(0);
    let painel = nucleo::painel::servir(nucleo.clone(), porta, axum::Router::new()).await?;
    println!("motor-llm {} — dados: {}", nucleo::VERSAO_MOTOR, nucleo.comp.dados.raiz.display());
    println!("gRPC: tcp {:?} · pipe {:?}", acessos.tcp, acessos.pipe);
    println!("API compatível com a OpenAI: {:?}", http.as_ref().map(|x| x.endereco));
    println!("painel (API): http://{painel}");
    for a in nucleo.avisos.lock().unwrap().iter() {
        println!("aviso: {a}");
    }
    tokio::signal::ctrl_c().await?;
    if let Some(x) = http {
        x.encerrar();
    }
    acessos.encerrar().await;
    Ok(())
}
