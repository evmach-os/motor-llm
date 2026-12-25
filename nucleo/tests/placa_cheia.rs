//! A placa enche no meio de uma resposta: o texto continua, igual e sem repetição, pela RAM. Depois, com a placa ainda
//! cheia, um pedido novo também responde; e a conversa segue viva.
//!
//! Precisa de uma GPU e do Gemma 4 E2B (guarda a conversa na placa; o Qwen3.5 não guarda) (`MOTOR_MODELOS`, padrão `../portable/dados/modelos`); sem eles, pula.

#[path = "../../motor/tests/comum/pular.rs"]
mod pular;

use nucleo::config::{Config, ConfigModelo, Dados, Residencia};
use protocolo::externo as ex;
use protocolo::externo::motor_client::MotorClient;
use std::path::PathBuf;
use tokio_stream::StreamExt;
use tonic::transport::{Channel, Endpoint};

const MODELO: &str = "gemma-4-E2B-it";

fn modelos() -> PathBuf {
    std::env::var("MOTOR_MODELOS").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../portable/dados/modelos"))
}

/// Gera uma resposta gulosa; `no_delta(n)` roda a cada pedaço de texto. Devolve os pedaços juntos e o `Fim`.
async fn gerar(c: &mut MotorClient<Channel>, pergunta: &str, no_delta: &dyn Fn(usize)) -> (String, ex::Fim) {
    let pedido = ex::PedidoGerar {
        mensagens: vec![ex::Mensagem { papel: "user".into(), partes: vec![ex::Parte { tipo: Some(ex::parte::Tipo::Texto(pergunta.into())) }] }],
        parametros: Some(ex::Parametros { max_tokens: Some(300), temperatura: Some(0.0), pensar: Some(false), ..Default::default() }),
        ..Default::default()
    };
    let mut f = c.gerar(pedido).await.unwrap().into_inner();
    let (mut texto, mut n) = (String::new(), 0);
    while let Some(ev) = f.next().await {
        match ev.unwrap().tipo {
            Some(ex::evento_geracao::Tipo::Delta(d)) => {
                texto.push_str(&d.texto);
                n += 1;
                no_delta(n);
            }
            Some(ex::evento_geracao::Tipo::Fim(fim)) => return (texto, fim),
            Some(ex::evento_geracao::Tipo::Erro(e)) => panic!("erro do motor: {}", e.mensagem),
            _ => {}
        }
    }
    panic!("a geração acabou sem o fim");
}

async fn continua_pela_ram() {
    nucleo::preparar_processo();
    let dados = std::env::temp_dir().join(format!("motor-llm-placa-cheia-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dados);
    let dados = Dados::resolver(Some(dados)).unwrap();
    let mut cfg = Config { pasta_modelos: modelos().canonicalize().unwrap().to_string_lossy().into(), modelo_padrao: MODELO.into(), ..Config::default() };
    cfg.modelos.clear();
    cfg.modelos.insert(MODELO.into(), ConfigModelo { dispositivo: "gpu:0".into(), residencia: Residencia::Ram, pre_carregar: false, ..ConfigModelo::default() });
    dados.gravar_config(&cfg).unwrap();
    let n = nucleo::Nucleo::iniciar(dados).unwrap();
    let acessos = nucleo::transporte::abrir(n.clone(), "127.0.0.1:0", "").await.unwrap();
    let mut c = MotorClient::new(Endpoint::from_shared(format!("http://{}", acessos.tcp.unwrap())).unwrap().connect().await.unwrap());
    let pergunta = "Escreva uma história longa, com muitos detalhes, sobre um castelo e um dragão.";

    let (normal, fim) = gerar(&mut c, pergunta, &|_| {}).await;
    assert_eq!(fim.metricas.unwrap().dispositivo, "gpu:0");

    // a placa enche depois de alguns pedaços: nenhuma reserva nova
    let (texto, fim) = gerar(&mut c, pergunta, &|n| {
        if n == 5 {
            motor::simular_placa_cheia(true);
        }
    })
    .await;
    let onde = fim.metricas.unwrap().dispositivo;
    eprintln!("normal: {normal}\ncheia ({onde}): {texto}");
    assert_eq!(texto.trim(), fim.texto.trim(), "o que saiu aos pedaços é a resposta inteira, sem repetir");
    assert_eq!(onde, "cpu", "a resposta precisava passar da memória já reservada na placa");
    // CPU e GPU arredondam diferente: compara o começo, que cobre a troca
    let comeco: String = normal.chars().take(60).collect();
    assert!(texto.starts_with(&comeco), "a resposta mudou: {texto}");

    // com a placa ainda cheia, um pedido novo responde pela CPU
    let (texto, fim) = gerar(&mut c, "Quanto é 2 + 2? Responda só o número.", &|_| {}).await;
    assert_eq!(fim.metricas.unwrap().dispositivo, "cpu");
    assert!(texto.contains('4'), "{texto}");
    motor::simular_placa_cheia(false);

    // com "usar a RAM" desligado, a resposta para onde deu, o pedido seguinte é recusado e nada vai para a CPU
    n.alterar_config(Config { usar_ram: false, ..n.config() }).unwrap();
    let (_, fim) = gerar(&mut c, pergunta, &|n| {
        if n == 5 {
            motor::simular_placa_cheia(true);
        }
    })
    .await;
    assert_eq!(fim.motivo, "limite");
    assert_eq!(fim.metricas.unwrap().dispositivo, "gpu:0");
    let pedido = ex::PedidoGerar {
        mensagens: vec![ex::Mensagem { papel: "user".into(), partes: vec![ex::Parte { tipo: Some(ex::parte::Tipo::Texto("Oi".into())) }] }],
        ..Default::default()
    };
    let mut f = c.gerar(pedido).await.unwrap().into_inner();
    let mut erro = String::new();
    while let Some(ev) = f.next().await {
        if let Ok(ex::EventoGeracao { tipo: Some(ex::evento_geracao::Tipo::Erro(e)) }) = ev {
            erro = e.mensagem;
        }
    }
    assert!(erro.contains("usar a RAM"), "{erro}");
    motor::simular_placa_cheia(false);
    let (texto, fim) = gerar(&mut c, "Quanto é 2 + 2? Responda só o número.", &|_| {}).await;
    assert_eq!(fim.metricas.unwrap().dispositivo, "gpu:0");
    assert!(texto.contains('4'), "{texto}");
}

fn falta() -> Option<String> {
    pular::falta_placa().or_else(|| pular::falta_modelo(&modelos().join(MODELO)))
}

fn main() -> std::process::ExitCode {
    pular::rodar(vec![pular::teste("a_placa_enche_e_a_resposta_continua_pela_ram", falta, || {
        tokio::runtime::Runtime::new().unwrap().block_on(continua_pela_ram())
    })])
}
