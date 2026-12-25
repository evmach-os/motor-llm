//! Qualidade, velocidade e memória de cada formato de peso e de cache, contra os pesos originais com o cache em f32.
//!
//! Para cada prompt: gera N tokens gulosos na referência e passa a MESMA sequência por cada combinação, posição a posição
//! (teacher forcing). Em cada posição compara: o token mais provável é o mesmo? E a divergência KL entre as duas
//! distribuições do próximo token. As contas são as de verdade (não simuladas), no dispositivo pedido. Os modelos são carregados
//! um de cada vez; os logits da referência ficam na RAM (Gemma 4: ~1 MB por posição, ~250 MB com os padrões).
//!
//!   MOTOR_MODELO=<pasta> cargo run --release -p motor --example qualidade_formatos -- [--dispositivo cpu|gpu:0]
//!       [--tokens 48] [--contexto 0] [--pesos original,q8,q6] [--cache f32,bf16,q8,q6]
//!
//! `--contexto N`: enche cada prompt até N tokens antes de comparar. O erro do cache só aparece com muitas posições
//! guardadas: meça também com 2000 ou mais.

use anyhow::{Result, anyhow, bail};
use motor::comum::{Calculo, ModeloLLM};
use motor::{FormatoCache, Precisao, pasta_modelo, prompt_chat, tokenizador, tokens_de_fim};
use std::time::Instant;

const PROMPTS: [&str; 5] = [
    "Qual é a capital do Brasil?",
    "Explique em três frases o que é uma GPU.",
    "Escreva uma função em Python que inverte uma lista.",
    "Você é um guarda num castelo e vê um estranho chegando. O que você diz?",
    "Resuma a história da Revolução Francesa em um parágrafo.",
];

const ENCHIMENTO: &str = "A vila acorda cedo, o ferreiro acende a forja e os barcos saem para o rio. ";

/// O que a referência fez num prompt: os ids, os tokens que ela escolheu e os logits de cada posição.
struct Referencia {
    ids: Vec<u32>,
    tokens: Vec<u32>,
    logits: Vec<Vec<f32>>,
}

#[derive(Default)]
struct Placar {
    iguais: usize,
    total: usize,
    soma_kl: f64,
    pior_kl: f64,
    prefill: (usize, f64),
    decode: (usize, f64),
    bytes_cache: usize,
}

fn softmax(l: &[f32]) -> Vec<f64> {
    let max = l.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let e: Vec<f64> = l.iter().map(|v| f64::from(v - max).exp()).collect();
    let s: f64 = e.iter().sum();
    e.into_iter().map(|v| v / s).collect()
}

fn kl(a: &[f32], b: &[f32]) -> f64 {
    softmax(a).iter().zip(softmax(b)).filter(|(x, _)| **x > 0.0).map(|(x, y)| x * (x / y.max(1e-30)).log2()).sum::<f64>().max(0.0)
}

fn lista<T>(args: &[String], nome: &str, padrao: &str, de: fn(&str) -> Option<T>) -> Result<Vec<T>> {
    let texto = args.windows(2).find(|w| w[0] == nome).map_or(padrao, |w| w[1].as_str());
    texto.split(',').map(|x| de(x).ok_or_else(|| anyhow!("{nome}: '{x}' não existe"))).collect()
}

fn referencia(m: &dyn ModeloLLM, calc: &dyn Calculo, ids: Vec<u32>, n: usize, fim: &[u32]) -> Referencia {
    let mut e = m.novo_estado_com(FormatoCache::F32);
    let mut l = m.forward(calc, &ids, &mut e, None);
    let (mut tokens, mut logits) = (Vec::new(), Vec::new());
    // sempre um a mais que os tokens: os logits depois do último também contam
    loop {
        let a = motor::ops::argmax(&l) as u32;
        logits.push(l);
        if tokens.len() == n || fim.contains(&a) {
            break;
        }
        tokens.push(a);
        l = m.forward(calc, &[a], &mut e, None);
    }
    Referencia { ids, tokens, logits }
}

/// O tempo é só o dos forwards: a comparação fica fora do relógio.
fn comparar(m: &dyn ModeloLLM, calc: &dyn Calculo, cache: FormatoCache, refs: &[Referencia]) -> Placar {
    let mut p = Placar::default();
    for r in refs {
        let mut e = m.novo_estado_com(cache);
        let t = Instant::now();
        let mut l = m.forward(calc, &r.ids, &mut e, None);
        p.prefill = (p.prefill.0 + r.ids.len(), p.prefill.1 + t.elapsed().as_secs_f64());
        for (i, certo) in r.logits.iter().enumerate() {
            let k = kl(certo, &l);
            p.total += 1;
            p.soma_kl += k;
            p.pior_kl = p.pior_kl.max(k);
            p.iguais += usize::from(motor::ops::argmax(certo) == motor::ops::argmax(&l));
            if let Some(&tok) = r.tokens.get(i) {
                let t = Instant::now();
                l = m.forward(calc, &[tok], &mut e, None);
                p.decode = (p.decode.0 + 1, p.decode.1 + t.elapsed().as_secs_f64());
            }
        }
        p.bytes_cache = p.bytes_cache.max(e.bytes());
    }
    p
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let valor = |nome: &str| args.windows(2).find(|w| w[0] == nome).map(|w| w[1].clone());
    let n: usize = valor("--tokens").map_or(Ok(48), |v| v.parse())?;
    let contexto: usize = valor("--contexto").map_or(Ok(0), |v| v.parse())?;
    let pesos = lista(&args, "--pesos", "original,q8,q6", Precisao::de)?;
    let caches = lista(&args, "--cache", "f32,bf16,q8,q6", FormatoCache::de)?;
    if pesos.is_empty() || caches.is_empty() {
        bail!("nada para medir");
    }
    let pasta = pasta_modelo();
    let tok = tokenizador(&pasta)?;
    let fim = tokens_de_fim(&pasta, &tok);
    let dispositivo = valor("--dispositivo");
    let codificar = |t: &str| -> Result<Vec<u32>> { Ok(tok.encode(t, false).map_err(anyhow::Error::msg)?.get_ids().to_vec()) };

    let mut prompts = Vec::new();
    let por_vez = codificar(ENCHIMENTO)?.len().max(1);
    for p in PROMPTS {
        let curto = codificar(&prompt_chat(&pasta, p)?)?;
        let vezes = contexto.saturating_sub(curto.len()).div_ceil(por_vez);
        prompts.push(if vezes == 0 { curto } else { codificar(&prompt_chat(&pasta, &format!("{}\n\n{p}", ENCHIMENTO.repeat(vezes)))?)? });
    }

    // a referência primeiro, e fora da memória antes dos outros
    let refs: Vec<Referencia> = {
        let m = motor::carregar_com(&pasta, Precisao::Original)?;
        let (nome, calc) = motor::dispositivo(dispositivo.as_deref())?;
        println!("{} · {nome} · referência: pesos originais, cache f32", m.descricao());
        prompts.into_iter().map(|ids| referencia(m.as_ref(), calc.as_ref(), ids, n, &fim)).collect()
    };

    println!("pesos    | cache | mesmo token | KL médio  | pior KL   | prefill tok/s | decode tok/s | pesos RAM MB | pesos placa MB | geração MB");
    for p in pesos {
        // a combinação que o motor recusa aparece com o motivo, sem carregar
        let servem: Vec<FormatoCache> = caches
            .iter()
            .copied()
            .filter(|c| match motor::conferir_formatos(&pasta, p, *c) {
                Ok(()) => true,
                Err(e) => {
                    println!("{:<8} | {:<5} | recusado: {e}", p.nome(), c.nome());
                    false
                }
            })
            .collect();
        if servem.is_empty() {
            continue;
        }
        let m = motor::carregar_com(&pasta, p)?;
        let (_, calc) = motor::dispositivo(dispositivo.as_deref())?;
        for c in servem {
            // descartado: na placa, sobe os pesos e carrega os kernels deste formato
            let mut aquece = m.novo_estado_com(c);
            for ids in [&[1u32, 2][..], &[3], &[4]] {
                let _ = m.forward(calc.as_ref(), ids, &mut aquece, None);
            }
            drop(aquece);
            let r = comparar(m.as_ref(), calc.as_ref(), c, &refs);
            println!(
                "{:<8} | {:<5} | {:>4}/{:<4} {:>5.1}% | {:.2e} | {:.2e} | {:>13.1} | {:>12.2} | {:>12.0} | {:>14.0} | {:>10.1}",
                p.nome(),
                c.nome(),
                r.iguais,
                r.total,
                100.0 * r.iguais as f64 / r.total.max(1) as f64,
                r.soma_kl / r.total.max(1) as f64,
                r.pior_kl,
                r.prefill.0 as f64 / r.prefill.1.max(1e-9),
                r.decode.0 as f64 / r.decode.1.max(1e-9),
                m.bytes_pesos() as f64 / 1e6,
                motor::bytes_na_placa(calc.as_ref()) as f64 / 1e6,
                r.bytes_cache as f64 / 1e6,
            );
        }
    }
    Ok(())
}
