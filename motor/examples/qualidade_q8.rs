//! Quanto o modelo muda com os pesos em Q8 (blocos de 32 int8 + escala f16) em vez de bf16?
//!
//! Para cada prompt: gera N tokens gulosos com os pesos originais (a referência) e passa a MESMA sequência
//! pelo modo Q8, posição a posição (teacher forcing). Compara, em cada posição: o token mais provável é o
//! mesmo? e a divergência KL entre as duas distribuições do próximo token.
//!
//!   MOTOR_MODELO=<pasta> cargo run --release -p motor --example qualidade_q8 [-- --tokens 48]

use motor::comum::{Calculo, Cpu};
use motor::precisao::{Modo, Simulado};
use motor::{carregar, pasta_modelo, prompt_chat, tokenizador, tokens_de_fim};

fn softmax(l: &[f32]) -> Vec<f64> {
    let max = l.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let e: Vec<f64> = l.iter().map(|v| f64::from(v - max).exp()).collect();
    let s: f64 = e.iter().sum();
    e.into_iter().map(|v| v / s).collect()
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let n: usize = args.windows(2).find(|w| w[0] == "--tokens").and_then(|w| w[1].parse().ok()).unwrap_or(48);
    let pasta = pasta_modelo();
    let m = carregar(&pasta)?;
    let tok = tokenizador(&pasta)?;
    let fim = tokens_de_fim(&pasta, &tok);
    let prompts = [
        "Qual é a capital do Brasil?",
        "Explique em três frases o que é uma GPU.",
        "Escreva uma função em Python que inverte uma lista.",
        "Você é um guarda num castelo e vê um estranho chegando. O que você diz?",
        "Resuma a história da Revolução Francesa em um parágrafo.",
    ];
    let q8 = Simulado(Modo::Q8);
    let (mut iguais, mut total, mut soma_kl, mut pior_kl) = (0usize, 0usize, 0.0f64, 0.0f64);
    for p in prompts {
        let ids = tok.encode(prompt_chat(&pasta, p)?.as_str(), false).map_err(anyhow::Error::msg)?.get_ids().to_vec();
        let (mut ea, mut eb) = (m.novo_estado(), m.novo_estado());
        let mut la = m.forward(&Cpu as &dyn Calculo, &ids, &mut ea, None);
        let mut lb = m.forward(&q8 as &dyn Calculo, &ids, &mut eb, None);
        let mut texto = Vec::new();
        let mut divergiu = None;
        for passo in 0..n {
            let (pa, pb) = (softmax(&la), softmax(&lb));
            let kl: f64 = pa.iter().zip(&pb).filter(|(x, _)| **x > 0.0).map(|(x, y)| x * (x / y.max(1e-30)).log2()).sum::<f64>().max(0.0);
            let (a, b) = (motor::ops::argmax(&la), motor::ops::argmax(&lb));
            total += 1;
            soma_kl += kl;
            pior_kl = pior_kl.max(kl);
            if a == b {
                iguais += 1;
            } else if divergiu.is_none() {
                divergiu = Some(passo);
            }
            if fim.contains(&(a as u32)) {
                break;
            }
            texto.push(a as u32);
            // a referência manda: os dois seguem pelo token da referência
            la = m.forward(&Cpu as &dyn Calculo, &[a as u32], &mut ea, None);
            lb = m.forward(&q8 as &dyn Calculo, &[a as u32], &mut eb, None);
        }
        println!("{p}\n  → {:?}\n  1ª divergência do token guloso: {divergiu:?}", tok.decode(&texto, true).unwrap_or_default());
    }
    println!(
        "\nQ8 × original: token mais provável igual em {iguais}/{total} posições ({:.1}%) · KL médio {:.2e} bits · pior {:.2e} bits",
        100.0 * iguais as f64 / total as f64,
        soma_kl / total as f64,
        pior_kl
    );
    Ok(())
}
