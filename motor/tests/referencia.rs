//! O motor contra a implementação OFICIAL (transformers, f32), gerada por `.\rodar.ps1 -Acao referencia`.
//! O modelo é o de `MOTOR_MODELO` (o `rodar.ps1 -Modelo` define). Um teste só: carregar o modelo uma vez.

#[path = "comum/pular.rs"]
mod pular;

use motor::comum::Observador;
use motor::{carregar, ops, pasta_modelo, tokenizador};
use serde::Deserialize;
use std::path::Path;

#[derive(Deserialize)]
struct Entrada {
    prompt: String,
    ids: Vec<u32>,
    top5: Vec<usize>,
    gerado_ids: Vec<u32>,
    gerado_texto: String,
}

fn ler_f32(p: &Path) -> Vec<f32> {
    std::fs::read(p).unwrap().as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect()
}

/// Erro relativo pela norma: ‖a − b‖ / ‖b‖.
fn erro_rel(a: &[f32], b: &[f32]) -> f32 {
    let dif: f32 = a.iter().zip(b).map(|(x, y)| (x - y) * (x - y)).sum::<f32>().sqrt();
    let norma: f32 = b.iter().map(|y| y * y).sum::<f32>().sqrt();
    dif / norma.max(1e-12)
}

fn motor_bate_com_a_referencia_oficial() {
    let pasta = pasta_modelo();
    let refd = pasta_da_referencia();
    let e: Entrada = serde_json::from_str(&std::fs::read_to_string(refd.join("entrada.json")).unwrap()).unwrap();

    // Tolerância: f32 contra f32 fica em ~1e-5. Com SRQ (Gemma QAT), a saída de cada linear é arredondada
    // numa grade: uma diferença de 1e-6 que cruza o meio do degrau vira um degrau inteiro — erro maior,
    // mas o comportamento (top-1, geração) tem que bater.
    let tolerancia: f32 = std::env::var("MOTOR_TOLERANCIA").ok().and_then(|v| v.parse().ok()).unwrap_or(1e-3);

    // 1) tokenizador
    let tok = tokenizador(&pasta).unwrap();
    let ids = tok.encode(e.prompt.as_str(), true).unwrap().get_ids().to_vec();
    assert_eq!(ids, e.ids, "tokenização diferente da oficial");
    println!("tokens ok: {ids:?}");

    // 2) camada a camada, no último token
    let modelo = carregar(&pasta).unwrap();
    let (disp, calc) = motor::dispositivo(None).unwrap(); // MOTOR_DISPOSITIVO (cpu | gpu)
    if disp == "gpu" {
        println!("GPU: aquecimento {:.1} s", motor::aquecer(modelo.as_ref(), calc.as_ref()).as_secs_f64());
    }
    let calc = calc.as_ref();
    println!("{} · {disp}", modelo.descricao());
    let h = modelo.hidden();
    let tipos = modelo.tipos_camadas();
    let camadas_ref = ler_f32(&refd.join("camadas.f32"));
    let mut estado = modelo.novo_estado();
    let mut capt: Vec<Vec<f32>> = Vec::new();
    let logits = modelo.forward(calc, &e.ids, &mut estado, Some(&mut capt as &mut dyn Observador));
    assert_eq!(capt.len() * h, camadas_ref.len(), "número de camadas diferente da referência");
    let mut pior = 0.0f32;
    for (i, c) in capt.iter().enumerate() {
        let er = erro_rel(c, &camadas_ref[i * h..(i + 1) * h]);
        pior = pior.max(er);
        let nome = if i == 0 { "embedding".to_string() } else { format!("camada {:>2} ({})", i - 1, tipos[i - 1]) };
        println!("{nome:<34} erro relativo {er:.2e}");
    }

    // 3) logits
    let logits_ref = ler_f32(&refd.join("logits.f32"));
    let er_logits = erro_rel(&logits, &logits_ref);
    let mut top: Vec<usize> = (0..logits.len()).collect();
    top.sort_by(|a, b| logits[*b].total_cmp(&logits[*a]));
    println!("logits: erro relativo {er_logits:.2e} · top5 motor {:?} · oficial {:?}", &top[..5], e.top5);

    // 4) geração gulosa
    let mut gerados = Vec::new();
    let mut l = logits;
    for _ in 0..e.gerado_ids.len() {
        let prox = ops::argmax(&l) as u32;
        gerados.push(prox);
        l = modelo.forward(calc, &[prox], &mut estado, None);
    }
    println!("gerado motor  : {:?}", tok.decode(&gerados, false).unwrap());
    println!("gerado oficial: {:?}", e.gerado_texto);
    println!("pior camada {pior:.2e} · tolerância {tolerancia:.0e}");

    assert!(pior < tolerancia, "camada diverge da referência: {pior:.2e}");
    assert!(er_logits < tolerancia, "logits divergem: {er_logits:.2e}");
    assert_eq!(top[0], e.top5[0], "token mais provável diferente");
    assert_eq!(gerados, e.gerado_ids, "geração gulosa diferente da oficial");
}

/// `MOTOR_SEM_SRQ` ⇒ compara contra a referência gerada com `--sem-srq`.
fn pasta_da_referencia() -> std::path::PathBuf {
    pasta_modelo().join(if std::env::var_os("MOTOR_SEM_SRQ").is_some() { "referencia-sem-srq" } else { "referencia" })
}

fn falta() -> Option<String> {
    let entrada = pasta_da_referencia().join("entrada.json");
    pular::falta_modelo(&pasta_modelo()).or_else(|| pular::falta_arquivo(&entrada, "falta a referência: rode .\\rodar.ps1 -Acao referencia -Modelo …"))
}

fn main() -> std::process::ExitCode {
    pular::rodar(vec![
        pular::teste("motor_bate_com_a_referencia_oficial", falta, motor_bate_com_a_referencia_oficial),
    ])
}
