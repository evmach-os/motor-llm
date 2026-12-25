//! Diagnóstico: quanto o modelo se afasta DE SI MESMO com uma perturbação de 1e-7 nas entradas das
//! lineares? Num modelo f32 comum o erro fica ~1e-6; com SRQ (grade int8 em toda linear) um arredondamento
//! que vira pode pular um degrau inteiro — e o erro "natural" do modelo fica muito maior.
//!
//!   cargo run --release -p motor --example sensibilidade

use motor::comum::{Calculo, Cpu, Linear, Observador};
use motor::{carregar, pasta_modelo, tokenizador};

struct Perturbado;

impl Calculo for Perturbado {
    fn linear(&self, x: &[f32], t: usize, l: &Linear) -> Vec<f32> {
        // perturbação relativa de ~1e-7, determinística e alternada
        let xp: Vec<f32> = x.iter().enumerate().map(|(i, v)| v * (1.0 + if i % 2 == 0 { 1e-7 } else { -1e-7 })).collect();
        Cpu.linear(&xp, t, l)
    }
}

fn erro_rel(a: &[f32], b: &[f32]) -> f32 {
    let d: f32 = a.iter().zip(b).map(|(x, y)| (x - y) * (x - y)).sum::<f32>().sqrt();
    d / b.iter().map(|y| y * y).sum::<f32>().sqrt().max(1e-12)
}

fn main() -> anyhow::Result<()> {
    let pasta = pasta_modelo();
    let m = carregar(&pasta)?;
    let ids = tokenizador(&pasta)?.encode("A capital do Brasil é", true).map_err(anyhow::Error::msg)?.get_ids().to_vec();
    let (mut a, mut b): (Vec<Vec<f32>>, Vec<Vec<f32>>) = (Vec::new(), Vec::new());
    let la = m.forward(&Cpu, &ids, &mut m.novo_estado(), Some(&mut a as &mut dyn Observador));
    let lb = m.forward(&Perturbado, &ids, &mut m.novo_estado(), Some(&mut b as &mut dyn Observador));
    for (i, (x, y)) in a.iter().zip(&b).enumerate() {
        println!("captura {i:>2}: motor × motor perturbado = {:.2e}", erro_rel(y, x));
    }
    println!("logits: {:.2e}", erro_rel(&lb, &la));
    Ok(())
}
