//! A comparação de modelos com o modelo de verdade: uma rodada curta (2 cenários de cada um dos 7 tipos) roda até o
//! fim, grava o `resultado.json` com a máquina, as respostas, as conferências e os tempos, aparece no histórico e
//! é apagada. Modelo: `MOTOR_MODELO_COMPARACAO` (padrão o Gemma 4 E2B na GPU, ou na CPU sem placa).

#[path = "../../motor/tests/comum/pular.rs"]
mod pular;

use nucleo::comparacao::ConfigRodada;
use nucleo::config::{Config, ConfigModelo, Dados, Residencia};
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn modelos() -> PathBuf {
    std::env::var("MOTOR_MODELOS").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../portable/dados/modelos"))
}

fn modelo() -> String {
    std::env::var("MOTOR_MODELO_COMPARACAO").unwrap_or_else(|_| "gemma-4-E2B-it".into())
}

fn rodada_curta() {
    let dados = std::env::temp_dir().join(format!("motor-llm-comparacao-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dados);
    let d = Dados::resolver(Some(dados.clone())).unwrap();
    let disp = if motor::placas().is_empty() { "cpu" } else { "gpu:0" };
    let mut cfg = Config { pasta_modelos: modelos().canonicalize().unwrap().to_string_lossy().into(), modelo_padrao: modelo(), ..Config::default() };
    cfg.modelos.clear();
    let res = if disp == "cpu" { Residencia::Ram } else { Residencia::Vram };
    cfg.modelos.insert(modelo(), ConfigModelo { dispositivo: disp.into(), residencia: res, pre_carregar: false, ..ConfigModelo::default() });
    d.gravar_config(&cfg).unwrap();
    let n = nucleo::Nucleo::iniciar(d).unwrap();

    let cat = n.comparador.catalogo();
    let tipos: Vec<String> = cat["tipos"].as_array().unwrap().iter().map(|t| t["tipo"].as_str().unwrap().to_string()).collect();
    assert_eq!(tipos.len(), 7);
    for t in cat["tipos"].as_array().unwrap() {
        assert!(t["quantidade"].as_u64().unwrap() >= 50, "{t}");
    }

    let id = n
        .comparador
        .iniciar(n.clone(), ConfigRodada { modelos: vec![modelo()], base: modelo(), tipos: tipos.clone(), por_tipo: 2, pensar: false, usar_referencia: false })
        .unwrap();
    assert!(n.comparador.iniciar(n.clone(), ConfigRodada { modelos: vec![], base: modelo(), tipos: tipos.clone(), por_tipo: 1, pensar: false, usar_referencia: false }).is_err(), "uma rodada de cada vez");
    let t = Instant::now();
    while n.comparador.andamento().rodando {
        assert!(t.elapsed() < Duration::from_secs(900), "a rodada não terminou: {:?}", n.comparador.andamento());
        std::thread::sleep(Duration::from_millis(200));
    }
    let a = n.comparador.andamento();
    assert_eq!(a.feitos, 14);
    println!("andamento final: {a:?} · {:.0} s", t.elapsed().as_secs_f64());

    let r = n.comparador.resultado(&id).unwrap();
    assert_eq!(r["completa"], true);
    assert!(r["maquina"]["ram_gb"].as_f64().unwrap() > 0.0);
    let m = &r["modelos"][0];
    assert_eq!(m["modelo"], modelo().as_str());
    let cs = m["cenarios"].as_array().unwrap();
    assert_eq!(cs.len(), 14);
    for c in cs {
        let erro = c["erro"].as_str().unwrap();
        println!(
            "{} {} {:.2} · {:.0} ms · {:?} · {}",
            if c["acerto"] == true { "OK " } else { "-- " },
            c["id"].as_str().unwrap(),
            c["pontuacao"].as_f64().unwrap(),
            c["total_ms"].as_f64().unwrap(),
            c["resposta"].as_str().unwrap().chars().take(70).collect::<String>(),
            if erro.is_empty() { c["conferencias"].as_array().unwrap().iter().filter(|x| x["ok"] == false).map(|x| x["detalhe"].as_str().unwrap().to_string()).collect::<Vec<_>>().join(" | ") } else { erro.to_string() }
        );
        assert!(erro.is_empty() || c["sem_suporte"] == true, "{}: {erro}", c["id"]);
        assert!(!c["conferencias"].as_array().unwrap().is_empty() || !erro.is_empty());
    }
    for t in &tipos {
        let pt = &m["por_tipo"][t];
        println!("{t:12} acerto {:.0}% · pontuação {:.2} · p95 {:.0} ms", pt["acerto"].as_f64().unwrap() * 100.0, pt["pontuacao"].as_f64().unwrap(), pt["ms_total_p95"].as_f64().unwrap());
    }
    // o Escolher da rodada não fica no aprendizado do dono
    assert!(n.comp.aprendizado.tarefas().tarefas.iter().all(|t| !t.tarefa.starts_with("comparacao/")));
    let h = n.comparador.historico();
    assert_eq!(h[0]["id"], id.as_str());
    n.comparador.apagar(&id).unwrap();
    assert!(n.comparador.historico().is_empty());
    drop(n);
    let _ = std::fs::remove_dir_all(&dados);
}

/// Com a referência embutida, a base (Gemma 4 E4B) não roda: entra com as respostas medidas no desenvolvimento,
/// marcada como referência — vale numa máquina sem o modelo baixado.
fn base_pela_referencia_embutida() {
    let dados = std::env::temp_dir().join(format!("motor-llm-comparacao-ref-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dados);
    let d = Dados::resolver(Some(dados.clone())).unwrap();
    // uma pasta de modelos vazia: a base não precisa estar no disco
    let vazia = dados.join("sem-modelos");
    std::fs::create_dir_all(&vazia).unwrap();
    let cfg = Config { pasta_modelos: vazia.to_string_lossy().into(), modelo_padrao: "gemma-4-E4B-it".into(), ..Config::default() };
    d.gravar_config(&cfg).unwrap();
    let n = nucleo::Nucleo::iniciar(d).unwrap();
    let cat = n.comparador.catalogo();
    assert_eq!(cat["referencia"]["modelo"], "gemma-4-E4B-it");
    assert_eq!(cat["referencia"]["cobre"], cat["referencia"]["total"]);
    let tipos: Vec<String> = cat["tipos"].as_array().unwrap().iter().map(|t| t["tipo"].as_str().unwrap().to_string()).collect();
    let id = n
        .comparador
        .iniciar(n.clone(), ConfigRodada { modelos: vec!["gemma-4-E4B-it".into()], base: "gemma-4-E4B-it".into(), tipos, por_tipo: 1, pensar: false, usar_referencia: true })
        .unwrap();
    let t = Instant::now();
    while n.comparador.andamento().rodando {
        assert!(t.elapsed() < Duration::from_secs(30), "a referência não devia rodar nada");
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(n.comparador.andamento().erros.is_empty(), "{:?}", n.comparador.andamento().erros);
    let r = n.comparador.resultado(&id).unwrap();
    let m = &r["modelos"][0];
    assert_eq!(m["referencia"], true);
    assert!(m["maquina_referencia"]["placas"].as_array().is_some_and(|p| !p.is_empty()));
    assert_eq!(m["cenarios"].as_array().unwrap().len(), 7);
    println!("referência: acerto {:.1}% em {:.1} s, sem rodar a base", m["resumo"]["acerto"].as_f64().unwrap() * 100.0, t.elapsed().as_secs_f64());
    drop(n);
    let _ = std::fs::remove_dir_all(&dados);
}

/// O que falta nesta máquina para estes testes.
fn falta() -> Option<String> {
    pular::falta_modelo(&modelos().join(modelo()))
}

fn main() -> std::process::ExitCode {
    pular::rodar(vec![
        pular::teste("rodada_curta", falta, rodada_curta),
        // esta não precisa do modelo: a base vem embutida
        pular::teste("base_pela_referencia_embutida", || None, base_pela_referencia_embutida),
    ])
}
