//! Imagem pelo contrato externo, de ponta a ponta, com o Gemma 4 na GPU: PNG numa sessão, o turno seguinte
//! reaproveitando o KV (com a imagem dentro), a mesma imagem como pixels BGRA crus (o formato da memória
//! compartilhada do modbridge) dando a mesma resposta, e os erros de mídia.
//!
//! Precisa do Gemma 4 (E2B, ou o de `MOTOR_MODELO_IMAGEM`) em `MOTOR_MODELOS` (padrão `../portable/dados/modelos`) com `referencia-imagem/`
//! (a imagem de teste) e de uma placa NVIDIA; sem isso, avisa e passa.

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

/// O modelo com visão (pasta em `MOTOR_MODELOS`): `MOTOR_MODELO_IMAGEM`, padrão o Gemma 4 E2B.
fn gemma() -> String {
    std::env::var("MOTOR_MODELO_IMAGEM").unwrap_or_else(|_| "gemma-4-E2B-it".into())
}

fn modelos() -> PathBuf {
    std::env::var("MOTOR_MODELOS").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../portable/dados/modelos"))
}

fn texto(t: &str) -> ex::Parte {
    ex::Parte { tipo: Some(ex::parte::Tipo::Texto(t.into())) }
}

fn imagem(dados: ex::imagem::Dados) -> ex::Parte {
    ex::Parte { tipo: Some(ex::parte::Tipo::Imagem(ex::Imagem { dados: Some(dados), orcamento_tokens: 0 })) }
}

/// `MOTOR_DETALHE=depuracao`: o nível que o painel usa (camadas e candidatos de cada token).
fn guloso() -> Option<ex::Parametros> {
    let detalhe = std::env::var("MOTOR_DETALHE").is_ok_and(|d| d == "depuracao").then_some(ex::Detalhe::Depuracao as i32);
    Some(ex::Parametros { max_tokens: Some(24), temperatura: Some(0.0), detalhe, ..Default::default() })
}

/// Pergunta avulsa → (texto, métricas) ou o erro.
async fn avulsa(c: &mut MotorClient<tonic::transport::Channel>, partes: Vec<ex::Parte>) -> Result<(String, ex::Metricas), ex::Erro> {
    let mut f = c
        .gerar(ex::PedidoGerar { modelo: gemma(), mensagens: vec![ex::Mensagem { papel: "user".into(), partes }], parametros: guloso(), ..Default::default() })
        .await
        .map_err(|s| ex::Erro { mensagem: s.message().into(), ..Default::default() })?
        .into_inner();
    while let Some(ev) = f.next().await {
        match ev.map_err(|s| ex::Erro { mensagem: s.message().into(), ..Default::default() })?.tipo {
            Some(ex::evento_geracao::Tipo::Fim(fim)) => return Ok((fim.texto, fim.metricas.unwrap_or_default())),
            Some(ex::evento_geracao::Tipo::Erro(e)) => return Err(e),
            _ => {}
        }
    }
    panic!("fluxo terminou sem fim")
}

async fn imagem_pelo_contrato() {
    nucleo::preparar_processo();
    let png_caminho = modelos().join(gemma()).join("referencia-imagem").join("imagem.png");
    let dados = std::env::temp_dir().join(format!("motor-llm-imagem-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dados);
    let dados = Dados::resolver(Some(dados)).unwrap();
    let mut cfg = Config { pasta_modelos: modelos().canonicalize().unwrap().to_string_lossy().into(), modelo_padrao: gemma(), ..Config::default() };
    cfg.modelos.clear();
    cfg.modelos.insert(gemma(), ConfigModelo { dispositivo: "gpu:0".into(), residencia: Residencia::Vram, pre_carregar: false, ..ConfigModelo::default() });
    dados.gravar_config(&cfg).unwrap();
    let n = nucleo::Nucleo::iniciar(dados).unwrap();
    let acessos = nucleo::transporte::abrir(n.clone(), "127.0.0.1:0", "").await.unwrap();
    let mut c = MotorClient::new(Endpoint::from_shared(format!("http://{}", acessos.tcp.unwrap())).unwrap().connect().await.unwrap())
        .max_decoding_message_size(64 << 20)
        .max_encoding_message_size(64 << 20);
    let lista = c.modelos(ex::Vazio {}).await.unwrap().into_inner();
    let g = lista.modelos.iter().find(|m| m.nome == gemma()).unwrap();
    assert!(g.capacidades.as_ref().unwrap().imagem, "o Gemma enxerga");

    let png = std::fs::read(&png_caminho).unwrap();

    // 1) sessão: imagem PNG + pergunta, depois um turno sobre a mesma imagem (KV com a imagem reaproveitado)
    let (tx, rx) = mpsc::unbounded_channel::<ex::DoCliente>();
    let mut entrada = c.canal(UnboundedReceiverStream::new(rx)).await.unwrap().into_inner();
    let mandar = |m: ex::do_cliente::Conteudo| tx.send(ex::DoCliente { conteudo: Some(m) }).unwrap();
    mandar(ex::do_cliente::Conteudo::AbrirSessao(ex::AbrirSessao { pedido_id: "a".into(), sessao_id: "olhar".into(), parametros: guloso(), ..Default::default() }));
    let gerar = |id: &str, partes: Vec<ex::Parte>| mandar(ex::do_cliente::Conteudo::Gerar(ex::Gerar { pedido_id: id.into(), sessao_id: "olhar".into(), partes, ..Default::default() }));
    gerar("g1", vec![imagem(ex::imagem::Dados::Codificada(png.clone())), texto("Descreva a imagem em uma frase.")]);
    let mut fins = Vec::new();
    while fins.len() < 2 {
        let m = tokio::time::timeout(Duration::from_secs(300), entrada.next()).await.unwrap().unwrap().unwrap();
        match m.conteudo.unwrap() {
            ex::do_motor::Conteudo::Fim(f) => {
                println!("{}: {:?} · {:?}", f.pedido_id, f.texto, f.metricas);
                let primeiro = fins.is_empty();
                fins.push(f);
                if primeiro {
                    gerar("g2", vec![texto("De que cor é a casa? Responda numa palavra.")]);
                }
            }
            ex::do_motor::Conteudo::Erro(e) => panic!("erro: {e:?}"),
            _ => {}
        }
    }
    assert!(fins[0].texto.to_lowercase().contains("casa"), "descreveu a casa: {:?}", fins[0].texto);
    let m2 = fins[1].metricas.clone().unwrap();
    assert!(m2.tokens_reusados >= 273, "o turno 2 reaproveita o KV com a imagem ({} reusados)", m2.tokens_reusados);
    assert!(fins[1].texto.to_lowercase().contains("vermelh"), "a casa é vermelha: {:?}", fins[1].texto);

    // 2) a mesma imagem como pixels BGRA crus (memória compartilhada do modbridge) = a mesma resposta do PNG
    let rgb = image::load_from_memory(&png).unwrap().to_rgb8();
    let (w, h) = (rgb.width(), rgb.height());
    let bgra: Vec<u8> = rgb.pixels().flat_map(|p| [p[2], p[1], p[0], 255]).collect();
    let pixels = ex::imagem::Dados::Pixels(ex::Pixels { largura: w, altura: h, passo: w * 4, formato: ex::FormatoPixel::Bgra8 as i32, dados: bgra });
    let pergunta = || texto("Descreva a imagem em uma frase.");
    let (t_png, _) = avulsa(&mut c, vec![imagem(ex::imagem::Dados::Codificada(png.clone())), pergunta()]).await.unwrap();
    let (t_bgra, m_bgra) = avulsa(&mut c, vec![imagem(pixels), pergunta()]).await.unwrap();
    println!("PNG: {t_png:?}\nBGRA: {t_bgra:?} · TTFT {:.0} ms", m_bgra.ttft_ms);
    assert_eq!(t_png, t_bgra, "PNG e BGRA cru dão a mesma resposta");

    // 3) erros de mídia
    let e = avulsa(&mut c, vec![imagem(ex::imagem::Dados::Codificada(vec![1, 2, 3])), pergunta()]).await.unwrap_err();
    assert!(e.mensagem.contains("não abre"), "imagem que não abre: {e:?}");
    let ruim = ex::Parte { tipo: Some(ex::parte::Tipo::Imagem(ex::Imagem { dados: Some(ex::imagem::Dados::Codificada(png)), orcamento_tokens: 100 })) };
    let e = avulsa(&mut c, vec![ruim, pergunta()]).await.unwrap_err();
    assert!(e.mensagem.contains("orçamento"), "orçamento inválido: {e:?}");

    // 4) BGRA cru e PNG da mesma imagem têm a MESMA identidade (pixels e hash) — logo os mesmos embeddings: o
    //    cache da torre devolve os vetores da primeira para a segunda
    let png = std::fs::read(&png_caminho).unwrap();
    let a = nucleo::multimodal::preparar(&ex::Imagem { dados: Some(ex::imagem::Dados::Codificada(png.clone())), orcamento_tokens: 0 }).unwrap();
    let bgra: Vec<u8> = rgb.pixels().flat_map(|p| [p[2], p[1], p[0], 255]).collect();
    let b = nucleo::multimodal::preparar(&ex::Imagem {
        dados: Some(ex::imagem::Dados::Pixels(ex::Pixels { largura: w, altura: h, passo: 0, formato: ex::FormatoPixel::Bgra8 as i32, dados: bgra })),
        orcamento_tokens: 0,
    })
    .unwrap();
    assert!(a.rgb == b.rgb && a.hash == b.hash, "PNG e BGRA viram os mesmos pixels e a mesma identidade");

    // 5) texto desenhado numa imagem sintética
    let placa = std::fs::read(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../ferramentas/amostras/placa.png")).unwrap();
    let (lido, _) = avulsa(&mut c, vec![imagem(ex::imagem::Dados::Codificada(placa)), texto("O que está escrito na placa? Responda só o texto.")]).await.unwrap();
    println!("placa: {lido:?}");
    assert!(lido.to_uppercase().contains("PADARIA") && lido.contains("42"), "lê o texto desenhado: {lido:?}");

    // 6) mídia grande: um quadro 1280×720 BGRA cru (3,7 MB, o máximo padrão da captura do modbridge) pelo gRPC
    let (gw, gh) = (1280u32, 720u32);
    let mut grande = vec![0u8; (gw * gh * 4) as usize];
    for y in 0..gh {
        for x in 0..gw {
            let p = rgb.get_pixel(x * w / gw, y * h / gh);
            let i = ((y * gw + x) * 4) as usize;
            grande[i..i + 4].copy_from_slice(&[p[2], p[1], p[0], 255]);
        }
    }
    let t = std::time::Instant::now();
    let pixels = ex::imagem::Dados::Pixels(ex::Pixels { largura: gw, altura: gh, passo: gw * 4, formato: ex::FormatoPixel::Bgra8 as i32, dados: grande });
    let (t_grande, m_grande) = avulsa(&mut c, vec![imagem(pixels), texto("Descreva a imagem em uma frase.")]).await.unwrap();
    println!("1280×720 BGRA (3,7 MB): {t_grande:?} · {:.0} ms · TTFT {:.0} ms", t.elapsed().as_secs_f64() * 1000.0, m_grande.ttft_ms);
    assert!(t_grande.to_lowercase().contains("casa"), "quadro grande: {t_grande:?}");
}

/// O que falta nesta máquina para estes testes.
fn falta() -> Option<String> {
    let png = modelos().join(gemma()).join("referencia-imagem").join("imagem.png");
    pular::falta_placa().or_else(|| pular::falta_modelo(&modelos().join(gemma()))).or_else(|| pular::falta_arquivo(&png, "falta a imagem de referência"))
}

/// Roda um teste assíncrono até o fim (o que o `#[tokio::test]` faria).
fn bloquear(f: impl Future<Output = ()>) {
    tokio::runtime::Builder::new_multi_thread().worker_threads(4).enable_all().build().unwrap().block_on(f)
}

fn main() -> std::process::ExitCode {
    pular::rodar(vec![
        pular::teste("imagem_pelo_contrato", falta, || bloquear(imagem_pelo_contrato())),
    ])
}
