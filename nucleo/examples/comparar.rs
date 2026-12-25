//! A comparação de modelos pela linha de comando (a mesma da tela "Comparar"), numa pasta de dados própria — não
//! esbarra num app aberto. Grava o `resultado.json` em `<saida>`.
//!
//!   cargo run --release -p nucleo --example comparar -- <saida.json> <base> [outros modelos…]
//!   variáveis: COMPARAR_POR_TIPO (0 = todos), COMPARAR_TIPOS (ex.: "json,escolher"), COMPARAR_PENSAR (1 = sim),
//!   COMPARAR_REFERENCIA (1 = a base pela referência embutida)
use nucleo::comparacao::ConfigRodada;
use nucleo::config::{Config, ConfigModelo, Dados, Residencia};
use std::time::{Duration, Instant};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let saida = a.get(1).expect("uso: comparar <saida.json> <base> [modelos…]").clone();
    let base = a.get(2).expect("falta o modelo base").clone();
    let modelos: Vec<String> = a[2..].to_vec();
    let por_tipo = std::env::var("COMPARAR_POR_TIPO").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    let pensar = std::env::var("COMPARAR_PENSAR").is_ok_and(|v| v == "1");
    let pasta_modelos = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../portable/dados/modelos").canonicalize().unwrap();
    let dados = std::env::temp_dir().join(format!("motor-llm-comparar-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dados);
    let d = Dados::resolver(Some(dados.clone())).unwrap();
    let disp = if motor::placas().is_empty() { "cpu" } else { "gpu:0" };
    let mut cfg = Config { pasta_modelos: pasta_modelos.to_string_lossy().into(), modelo_padrao: base.clone(), ..Config::default() };
    cfg.modelos.clear();
    for m in &modelos {
        cfg.modelos.insert(m.clone(), ConfigModelo { dispositivo: disp.into(), residencia: if disp == "cpu" { Residencia::Ram } else { Residencia::Vram }, pre_carregar: false, ..ConfigModelo::default() });
    }
    d.gravar_config(&cfg).unwrap();
    let n = nucleo::Nucleo::iniciar(d).unwrap();
    let cat = n.comparador.catalogo();
    let todos: Vec<String> = cat["tipos"].as_array().unwrap().iter().map(|t| t["tipo"].as_str().unwrap().to_string()).collect();
    let tipos = std::env::var("COMPARAR_TIPOS").map(|v| v.split(',').map(|s| s.trim().to_string()).collect()).unwrap_or(todos);
    let id = n.comparador.iniciar(n.clone(), ConfigRodada { modelos: modelos.clone(), base: base.clone(), tipos, por_tipo, pensar, usar_referencia: std::env::var("COMPARAR_REFERENCIA").is_ok_and(|v| v == "1") }).unwrap_or_else(|e| panic!("{e}"));
    let t = Instant::now();
    let mut ultimo = String::new();
    while n.comparador.andamento().rodando {
        let a = n.comparador.andamento();
        let agora = format!("{} · {} · {}/{}", a.modelo, a.tipo, a.feitos, a.total);
        if agora != ultimo && (a.feitos.is_multiple_of(25) || a.tipo != ultimo.split(" · ").nth(1).unwrap_or_default()) {
            println!("[{:>5.0} s] {agora}", t.elapsed().as_secs_f64());
            ultimo = agora;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    let r = n.comparador.resultado(&id).unwrap();
    std::fs::write(&saida, serde_json::to_vec_pretty(&r).unwrap()).unwrap();
    for m in r["modelos"].as_array().unwrap() {
        println!("== {} ({}): acerto {:.1}% · pontuação {:.3} · p95 {:.0} ms · carga {:.0} ms {}", m["modelo"], m["dispositivo"], m["resumo"]["acerto"].as_f64().unwrap_or(0.0) * 100.0, m["resumo"]["pontuacao"].as_f64().unwrap_or(0.0), m["resumo"]["ms_total_p95"].as_f64().unwrap_or(0.0), m["carga_ms"].as_f64().unwrap_or(0.0), m["erro"].as_str().unwrap_or(""));
        if let Some(pt) = m["por_tipo"].as_object() {
            for (tipo, v) in pt {
                println!("   {tipo:12} acerto {:>5.1}% · p50 {:>6.0} ms · p95 {:>6.0} ms · {}", v["acerto"].as_f64().unwrap_or(0.0) * 100.0, v["ms_total_p50"].as_f64().unwrap_or(0.0), v["ms_total_p95"].as_f64().unwrap_or(0.0), v.get("contra_base").map(|c| format!("contra a base {:+.1} pts ({} ganhos, {} perdas)", c["pontos"].as_f64().unwrap_or(0.0), c["ganhos"], c["perdas"])).unwrap_or_default());
            }
        }
    }
    println!("erros: {:?}", n.comparador.andamento().erros);
    println!("{:.0} s · resultado em {saida}", t.elapsed().as_secs_f64());
    drop(n);
    let _ = std::fs::remove_dir_all(&dados);
}
