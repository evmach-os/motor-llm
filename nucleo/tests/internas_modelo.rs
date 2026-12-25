//! As ferramentas internas com o modelo de verdade, pelo contrato gRPC (como um programa cliente):
//! - "por padrão": a conta e a data saem certas e o `Fim` traz os usos (o fluxo também avisa na hora);
//! - "sob demanda": sem o campo, o modelo não vê as internas; com `[calculadora]`, vê só ela;
//! - lista vazia = nenhuma; nome errado = erro na entrada.
//!
//! Modelo: `MOTOR_MODELO_FERRAMENTAS` (pasta em `MOTOR_MODELOS`), padrão o Gemma 4 E2B na GPU (ou na CPU sem placa).

#[path = "../../motor/tests/comum/pular.rs"]
mod pular;

use nucleo::config::{Config, ConfigFerramentas, ConfigModelo, Dados, ModoFerramentas, Residencia};
use protocolo::externo as ex;
use protocolo::externo::motor_client::MotorClient;
use std::path::PathBuf;
use tokio_stream::StreamExt;
use tonic::transport::Endpoint;

fn modelos() -> PathBuf {
    std::env::var("MOTOR_MODELOS").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../portable/dados/modelos"))
}

fn modelo() -> String {
    std::env::var("MOTOR_MODELO_FERRAMENTAS").unwrap_or_else(|_| "gemma-4-E2B-it".into())
}

struct Resposta {
    texto: String,
    usos_no_fim: Vec<ex::UsoFerramenta>,
    usos_no_fluxo: usize,
    metricas: ex::Metricas,
}

async fn perguntar(c: &mut MotorClient<tonic::transport::Channel>, texto: &str, internas: Option<&[&str]>) -> Result<Resposta, tonic::Status> {
    let pedido = ex::PedidoGerar {
        modelo: modelo(),
        mensagens: vec![ex::Mensagem { papel: "user".into(), partes: vec![ex::Parte { tipo: Some(ex::parte::Tipo::Texto(texto.into())) }] }],
        parametros: Some(ex::Parametros { max_tokens: Some(160), temperatura: Some(0.0), pensar: Some(false), ..Default::default() }),
        ferramentas_internas: internas.map(|n| ex::FerramentasInternas { nomes: n.iter().map(|x| x.to_string()).collect() }),
        ..Default::default()
    };
    let mut f = c.gerar(pedido).await?.into_inner();
    let mut usos_no_fluxo = 0;
    while let Some(ev) = f.next().await {
        match ev?.tipo {
            Some(ex::evento_geracao::Tipo::UsoFerramenta(_)) => usos_no_fluxo += 1,
            Some(ex::evento_geracao::Tipo::Fim(fim)) => {
                return Ok(Resposta { texto: fim.texto, usos_no_fim: fim.usos, usos_no_fluxo, metricas: fim.metricas.unwrap_or_default() });
            }
            Some(ex::evento_geracao::Tipo::Erro(e)) => return Err(tonic::Status::internal(e.mensagem)),
            _ => {}
        }
    }
    Err(tonic::Status::internal("fluxo terminou sem fim"))
}

async fn subir(modo: ModoFerramentas) -> (std::sync::Arc<nucleo::Nucleo>, MotorClient<tonic::transport::Channel>) {
    let dados = std::env::temp_dir().join(format!("motor-llm-internas-{}-{}", modo.nome(), std::process::id()));
    let _ = std::fs::remove_dir_all(&dados);
    let dados = Dados::resolver(Some(dados)).unwrap();
    let disp = if motor::placas().is_empty() { "cpu" } else { "gpu:0" };
    let mut cfg = Config {
        pasta_modelos: modelos().canonicalize().unwrap().to_string_lossy().into(),
        modelo_padrao: modelo(),
        ferramentas_internas: ConfigFerramentas { modo, ..ConfigFerramentas::default() },
        ..Config::default()
    };
    cfg.modelos.clear();
    let res = if disp == "cpu" { Residencia::Ram } else { Residencia::Vram };
    cfg.modelos.insert(modelo(), ConfigModelo { dispositivo: disp.into(), residencia: res, pre_carregar: false, ..ConfigModelo::default() });
    dados.gravar_config(&cfg).unwrap();
    let n = nucleo::Nucleo::iniciar(dados).unwrap();
    let acessos = nucleo::transporte::abrir(n.clone(), "127.0.0.1:0", "").await.unwrap();
    let c = MotorClient::new(Endpoint::from_shared(format!("http://{}", acessos.tcp.unwrap())).unwrap().connect().await.unwrap());
    (n, c)
}

fn usou(r: &Resposta, nome: &str) -> bool {
    r.usos_no_fim.iter().any(|u| u.nome == nome && !u.erro)
}

async fn ferramentas_internas_com_o_modelo() {
    nucleo::preparar_processo();
    // 1) ativado por padrão: conta e data certas, com os usos no fluxo e no Fim
    let (_n, mut c) = subir(ModoFerramentas::Padrao).await;
    let conta = perguntar(&mut c, "Quanto é 1234 × 5678? Responda só o número.", None).await.unwrap();
    println!("conta: {:?} · usos {:?}", conta.texto, conta.usos_no_fim.iter().map(|u| (&u.nome, &u.argumentos_json, &u.resultado)).collect::<Vec<_>>());
    assert!(usou(&conta, "calculadora"), "não usou a calculadora: {:?}", conta.texto);
    assert!(conta.texto.replace(['.', ' '], "").contains("7006652"), "conta errada: {:?}", conta.texto);
    assert_eq!(conta.usos_no_fluxo, conta.usos_no_fim.len(), "o fluxo avisa cada uso na hora");
    // com ferramenta são 2+ rodadas: o total vai do pedido à resposta final, com a execução das ferramentas dentro
    let m = &conta.metricas;
    let ms_ferramentas: f64 = conta.usos_no_fim.iter().map(|u| u.ms).sum();
    println!("conta: 1º token {:.0} ms · resposta completa {:.0} ms · decode {:.0} ms · ferramentas {ms_ferramentas:.1} ms", m.ttft_ms, m.total_ms, m.decode_ms);
    assert!(m.total_ms > m.ttft_ms && m.total_ms + 1.0 >= m.espera_fila_ms + m.prefill_ms + m.decode_ms + ms_ferramentas, "total incompleto: {m:?}");

    let data = perguntar(&mut c, "Em que dia da semana caiu 7 de setembro de 2022? Responda só o dia.", None).await.unwrap();
    println!("data: {:?} · usos {:?}", data.texto, data.usos_no_fim.iter().map(|u| (&u.nome, &u.argumentos_json)).collect::<Vec<_>>());
    assert!(usou(&data, "calendario"), "não usou o calendário: {:?}", data.texto);
    assert!(data.texto.to_lowercase().contains("quarta"), "dia errado: {:?}", data.texto);

    // lista vazia = nenhuma, mesmo no modo por padrão
    let sem = perguntar(&mut c, "Quanto é 1234 × 5678? Responda só o número.", Some(&[])).await.unwrap();
    assert!(sem.usos_no_fim.is_empty(), "lista vazia devia desligar as internas");
    // nome errado: erro na entrada
    let e = perguntar(&mut c, "oi", Some(&["calculator"])).await.err().expect("nome errado devia falhar");
    assert!(e.message().contains("calculator"), "{e:?}");
    drop(c);

    // 2) sob demanda: sem o campo, nenhuma; com [calculadora], só ela
    let (_n2, mut c2) = subir(ModoFerramentas::SobDemanda).await;
    let sem_campo = perguntar(&mut c2, "Quanto é 1234 × 5678? Responda só o número.", None).await.unwrap();
    assert!(sem_campo.usos_no_fim.is_empty(), "sob demanda sem o campo não devia usar nada");
    let com = perguntar(&mut c2, "Quanto é 1234 × 5678? Responda só o número.", Some(&["calculadora"])).await.unwrap();
    assert!(usou(&com, "calculadora"), "sob demanda com [calculadora] devia usar a calculadora: {:?}", com.texto);
    assert!(com.texto.replace(['.', ' '], "").contains("7006652"), "{:?}", com.texto);
    println!("sob demanda: sem campo {:?} · com calculadora {:?}", sem_campo.texto, com.texto);
}

/// O que falta nesta máquina para estes testes.
fn falta() -> Option<String> {
    pular::falta_modelo(&modelos().join(modelo()))
}

/// Roda um teste assíncrono até o fim (o que o `#[tokio::test]` faria).
fn bloquear(f: impl Future<Output = ()>) {
    tokio::runtime::Builder::new_multi_thread().worker_threads(4).enable_all().build().unwrap().block_on(f)
}

fn main() -> std::process::ExitCode {
    pular::rodar(vec![
        pular::teste("ferramentas_internas_com_o_modelo", falta, || bloquear(ferramentas_internas_com_o_modelo())),
    ])
}
