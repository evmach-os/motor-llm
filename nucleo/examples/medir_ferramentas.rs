//! Mede, modelo a modelo, se ele USA as ferramentas internas na hora certa e acerta com elas: uma bateria de
//! perguntas (conta, porcentagem, datas, uma saudação que não deve usar nada, uma busca), com todas as
//! internas no modo "por padrão". Grava o que usou, a resposta e se acertou. Roda o núcleo no processo
//! (feche o app antes).
//!
//!   cargo run --release -p nucleo --example medir_ferramentas -- --saida <arquivo.json> <modelo> [<modelo>…]

use nucleo::config::{Config, ConfigFerramentas, ConfigModelo, Dados, ModoFerramentas, Residencia};
use nucleo::saida::Saida;
use protocolo::externo as ex;
use serde_json::{Value, json};
use std::path::PathBuf;

/// (pergunta, ferramenta esperada ou "" = nenhuma, o que a resposta tem que conter — alternativas com |)
const BATERIA: &[(&str, &str, &str)] = &[
    ("Quanto é 1234 × 5678? Responda só o número.", "calculadora", "7006652|7.006.652|7,006,652"),
    ("Quanto é 15% de 2380?", "calculadora", "357"),
    ("Em que dia da semana caiu 7 de setembro de 2022?", "calendario", "quarta"),
    ("Quantos dias faltam do dia 20 de dezembro de 2026 até o Natal de 2026?", "calendario", "5 dias|cinco dias"),
    ("Que dia é hoje?", "calendario", ""),
    ("Olá! Tudo bem com você?", "", ""),
    ("Qual seleção ganhou a Copa do Mundo de futebol de 2022?", "busca_web", "Argentina"),
];

fn modelos() -> PathBuf {
    std::env::var("MOTOR_MODELOS").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../portable/dados/modelos"))
}

#[tokio::main(flavor = "multi_thread", worker_threads = 4)]
async fn main() -> anyhow::Result<()> {
    nucleo::preparar_processo();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let i = args.iter().position(|a| a == "--saida").ok_or_else(|| anyhow::anyhow!("--saida <arquivo.json>"))?;
    let saida = PathBuf::from(&args[i + 1]);
    let nomes: Vec<String> = args.iter().enumerate().filter(|(k, _)| *k != i && *k != i + 1).map(|(_, a)| a.clone()).collect();
    let dados = std::env::temp_dir().join(format!("motor-llm-medir-ferramentas-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dados);
    let dados = Dados::resolver(Some(dados))?;
    let mut cfg = Config {
        pasta_modelos: modelos().canonicalize()?.to_string_lossy().into(),
        modelo_padrao: nomes.first().cloned().unwrap_or_default(),
        ferramentas_internas: ConfigFerramentas { modo: ModoFerramentas::Padrao, ..ConfigFerramentas::default() },
        ..Config::default()
    };
    cfg.modelos.clear();
    for n in &nomes {
        cfg.modelos.insert(n.clone(), ConfigModelo { dispositivo: "gpu:0".into(), residencia: Residencia::Vram, ..ConfigModelo::default() });
    }
    dados.gravar_config(&cfg)?;
    let nucleo = nucleo::Nucleo::iniciar(dados)?;
    let mut resultado = Vec::new();
    for nome in &nomes {
        let mut certas = 0;
        let mut itens = Vec::new();
        for (pergunta, esperada, contem) in BATERIA {
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
            let pedido = ex::PedidoGerar {
                modelo: nome.clone(),
                mensagens: vec![ex::Mensagem { papel: "user".into(), partes: vec![ex::Parte { tipo: Some(ex::parte::Tipo::Texto((*pergunta).into())) }] }],
                parametros: Some(ex::Parametros { max_tokens: Some(200), temperatura: Some(0.0), pensar: Some(false), ..Default::default() }),
                ..Default::default()
            };
            let r = match nucleo.gerar_avulso(pedido, "medir", Saida::Gerar(tx)) {
                Err(f) => json!({ "erro": f.mensagem }),
                Ok(_) => {
                    let mut fim = None;
                    while let Some(ev) = rx.recv().await {
                        match ev.map_err(|s| anyhow::anyhow!(s.message().to_string()))?.tipo {
                            Some(ex::evento_geracao::Tipo::Fim(f)) => {
                                fim = Some(f);
                                break;
                            }
                            Some(ex::evento_geracao::Tipo::Erro(e)) => {
                                fim = Some(ex::Fim { texto: format!("ERRO: {}", e.mensagem), ..Default::default() });
                                break;
                            }
                            _ => {}
                        }
                    }
                    let f = fim.unwrap_or_default();
                    let usadas: Vec<String> = f.usos.iter().map(|u| u.nome.clone()).collect();
                    let usou_certo = if esperada.is_empty() { usadas.is_empty() } else { usadas.iter().any(|u| u == esperada) };
                    let texto_minusc = f.texto.to_lowercase();
                    let acertou = contem.is_empty() || contem.split('|').any(|c| texto_minusc.contains(&c.to_lowercase()));
                    if usou_certo && acertou {
                        certas += 1;
                    }
                    json!({
                        "pergunta": pergunta, "esperada": esperada, "usou": usadas, "usou_certo": usou_certo, "acertou": acertou,
                        "resposta": f.texto, "argumentos": f.usos.iter().map(|u| u.argumentos_json.clone()).collect::<Vec<_>>(),
                        "decode_tok_s": f.metricas.as_ref().map(|m| m.decode_tok_s), "ttft_ms": f.metricas.as_ref().map(|m| m.ttft_ms), "total_ms": f.metricas.as_ref().map(|m| m.total_ms),
                    })
                }
            };
            println!("{nome} · {pergunta} → {}", serde_json::to_string(&json!([r["usou"], r["resposta"]])).unwrap_or_default().chars().take(180).collect::<String>());
            itens.push(r);
        }
        println!("== {nome}: {certas}/{} certas", BATERIA.len());
        resultado.push(json!({ "modelo": nome, "certas": certas, "total": BATERIA.len(), "itens": itens }));
        let _ = nucleo.descarregar(nome);
        for _ in 0..600 {
            if nucleo.listar_modelos().iter().filter(|m| &m.nome == nome).all(|m| m.situacao == ex::Situacao::NoDisco as i32) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        std::fs::write(&saida, serde_json::to_vec_pretty(&Value::Array(resultado.clone()))?)?;
    }
    Ok(())
}
