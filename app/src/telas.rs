//! As telas (o front React em `../dist`, embutido no executável) servidas pelo próprio app, na mesma origem
//! da API do painel. Rota desconhecida devolve o `index.html` (o roteador do React decide a tela).

use axum::Router;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use rust_embed::Embed;
use tokio::sync::mpsc::UnboundedSender;

#[derive(Embed)]
#[folder = "../dist"]
struct Dist;

/// Pedidos que chegam pela API e são da janela (não do núcleo).
pub enum PedidoJanela {
    /// outra cópia do app foi aberta: traz esta para a frente
    Mostrar,
    /// sair de verdade (o mesmo do "Sair" da bandeja) — usado pela validação e pelo rodar.ps1
    Sair,
}

const SEM_TELAS: &str = "<!doctype html><meta charset=utf-8><title>EvMach Motor LLM</title>\
<body style=\"font-family:system-ui;padding:2rem\"><h1>As telas não foram construídas</h1>\
<p>Gere o executável com <code>.\\rodar.ps1 -Acao portable</code> (ele constrói o painel antes).</p>\
<p>O motor e o gRPC estão funcionando mesmo assim.</p></body>";

fn arquivo(caminho: &str) -> Response {
    let caminho = caminho.trim_start_matches('/');
    let caminho = if caminho.is_empty() { "index.html" } else { caminho };
    match Dist::get(caminho) {
        Some(f) => {
            let tipo = mime_guess::from_path(caminho).first_or_octet_stream();
            // index.html nunca em cache (aponta para os arquivos com hash da versão)
            let cache = if caminho == "index.html" { "no-cache" } else { "public, max-age=31536000, immutable" };
            ([(header::CONTENT_TYPE, tipo.as_ref().to_string()), (header::CACHE_CONTROL, cache.to_string())], f.data.into_owned()).into_response()
        }
        None if caminho.starts_with("api/") => StatusCode::NOT_FOUND.into_response(),
        None => match Dist::get("index.html") {
            Some(f) => ([(header::CONTENT_TYPE, "text/html; charset=utf-8".to_string())], f.data.into_owned()).into_response(),
            None => ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], SEM_TELAS).into_response(),
        },
    }
}

/// `config.js` do executável: mesma origem, sem base de API.
async fn config_js() -> Response {
    let corpo = format!(
        "window.__APP_CONFIG__ = {{ API_URL: \"\", APP_NAME: \"EvMach Motor LLM\", APP_VERSION: \"{}\", APP_COMPANY: \"EvMach\", NO_APP: true }};",
        nucleo::VERSAO_MOTOR
    );
    ([(header::CONTENT_TYPE, "application/javascript; charset=utf-8")], corpo).into_response()
}

pub fn rotas(janela: UnboundedSender<PedidoJanela>) -> Router {
    let j2 = janela.clone();
    Router::new()
        .route("/config.js", get(config_js))
        .route(
            "/api/janela/mostrar",
            post(move || {
                let _ = janela.send(PedidoJanela::Mostrar);
                async { StatusCode::NO_CONTENT }
            }),
        )
        .route(
            "/api/janela/sair",
            post(move || {
                let _ = j2.send(PedidoJanela::Sair);
                async { StatusCode::NO_CONTENT }
            }),
        )
        .fallback(|uri: axum::http::Uri| async move { arquivo(uri.path()) })
}
