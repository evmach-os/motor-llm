//! Perfil do decode na GPU: onde vai o tempo de cada token.
//!
//!   MOTOR_MODELO=/modelos/<modelo> cargo run --release -p motor --example perfil
//!
//! 0. forward RESIDENTE (o padrão na GPU): ms por token, CPU enfileirando × esperando a placa;
//! 1. decode linear a linear (o caminho antigo, 20 tokens): tempo total × tempo nas lineares, por forma;
//! 2. cada forma isolada, repetida: o custo por chamada sem o resto do modelo;
//! 3. o piso: uma chamada minúscula (16×128) — o custo fixo de ir e voltar da placa.

use motor::comum::{Calculo, Formato, Linear};
use motor::gpu::Gpu;
use motor::{aquecer, carregar, ops, pasta_modelo, tokenizador};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// Embrulha a GPU e anota cada chamada: chave = (entrada, saida total, nº de partes fundidas, tokens).
struct Perfil<'a> {
    dentro: &'a Gpu,
    mapa: Mutex<HashMap<(usize, usize, usize, usize), (u64, f64)>>,
}

impl Perfil<'_> {
    fn anotar(&self, chave: (usize, usize, usize, usize), ms: f64) {
        let mut m = self.mapa.lock().unwrap();
        let e = m.entry(chave).or_insert((0, 0.0));
        e.0 += 1;
        e.1 += ms;
    }
}

impl Calculo for Perfil<'_> {
    fn linear(&self, x: &[f32], t: usize, l: &Linear) -> Vec<f32> {
        let i = Instant::now();
        let y = self.dentro.linear(x, t, l);
        self.anotar((l.entrada, l.saida, 1, t), i.elapsed().as_secs_f64() * 1000.0);
        y
    }
    fn lineares(&self, x: &[f32], t: usize, ls: &[&Linear]) -> Vec<Vec<f32>> {
        let i = Instant::now();
        let y = self.dentro.lineares(x, t, ls);
        self.anotar((ls[0].entrada, ls.iter().map(|l| l.saida).sum(), ls.len(), t), i.elapsed().as_secs_f64() * 1000.0);
        y
    }
}

fn main() -> anyhow::Result<()> {
    let pasta = pasta_modelo();
    let m = carregar(&pasta)?;
    let tok = tokenizador(&pasta)?;
    let gpu = Gpu::novo()?;
    println!("{} · aquecimento {:.1} s", m.descricao(), aquecer(m.as_ref(), &gpu).as_secs_f64());
    println!("pesos na placa: {:.2} GB", gpu.bytes_residentes() as f64 / 1e9);

    let ids = tok.encode("Explique em três frases o que é uma GPU.", true).map_err(anyhow::Error::msg)?.get_ids().to_vec();

    // 0) o forward RESIDENTE (padrão na GPU): tempo por token, quanto é CPU enfileirando × esperando a placa
    {
        let mut est = m.novo_estado();
        let mut l = m.forward(&gpu, &ids, &mut est, None);
        for _ in 0..12 {
            let p = ops::argmax(&l) as u32;
            l = m.forward(&gpu, &[p], &mut est, None);
        }
        let n = 60;
        let (t, e0) = (Instant::now(), motor::residente::segundos_esperando());
        for _ in 0..n {
            let p = ops::argmax(&l) as u32;
            l = m.forward(&gpu, &[p], &mut est, None);
        }
        let total = t.elapsed().as_secs_f64() * 1000.0 / n as f64;
        let espera = (motor::residente::segundos_esperando() - e0) * 1000.0 / n as f64;
        println!("
== forward residente ({n} tokens) ==");
        println!(
            "por token: {total:.1} ms ({:.1} tok/s) · CPU enfileirando {:.1} ms · esperando a placa {espera:.1} ms",
            1000.0 / total,
            total - espera
        );
    }

    // 1) decode real, linear a linear (o caminho antigo: o Perfil embrulha a GPU e não repassa `gpu()`)
    // o `Perfil` não repassa `gpu()`: o modelo vai pelo caminho linear a linear do início ao fim
    let base = Perfil { dentro: &gpu, mapa: Mutex::default() };
    let mut est = m.novo_estado();
    let mut l = m.forward(&base, &ids, &mut est, None);
    // alguns tokens para a placa subir o clock, sem medir
    for _ in 0..12 {
        let p = ops::argmax(&l) as u32;
        l = m.forward(&base, &[p], &mut est, None);
    }
    let perfil = Perfil { dentro: &gpu, mapa: Mutex::default() };
    let n = 20;
    let t = Instant::now();
    for _ in 0..n {
        let p = ops::argmax(&l) as u32;
        l = m.forward(&perfil, &[p], &mut est, None);
    }
    let total = t.elapsed().as_secs_f64() * 1000.0 / n as f64;
    let mapa = perfil.mapa.lock().unwrap().clone();
    let lin: f64 = mapa.values().map(|v| v.1).sum::<f64>() / n as f64;
    let chamadas: u64 = mapa.values().map(|v| v.0).sum::<u64>() / n as u64;
    println!("\n== decode real ({n} tokens) ==");
    println!("por token: {total:.1} ms total · {lin:.1} ms nas lineares ({chamadas} chamadas) · {:.1} ms fora delas", total - lin);
    println!("{:>8} {:>8} {:>6} {:>10} {:>10} {:>10}", "entrada", "saida", "partes", "chamadas/t", "ms/chamada", "ms/token");
    let mut linhas: Vec<_> = mapa.iter().collect();
    linhas.sort_by(|a, b| b.1.1.total_cmp(&a.1.1));
    for ((e, s, p, _), (c, ms)) in &linhas {
        println!("{e:>8} {s:>8} {p:>6} {:>10} {:>10.3} {:>10.2}", c / n as u64, ms / *c as f64, ms / n as f64);
    }

    // 1b) o mesmo decode com cada etapa sincronizada à parte: subir x · alocar z · kernel · baixar z
    motor::gpu::perfil(true);
    for _ in 0..n {
        let p = ops::argmax(&l) as u32;
        l = m.forward(&base, &[p], &mut est, None);
    }
    motor::gpu::perfil(false);
    let mut etapas = motor::gpu::tempos_perfil();
    etapas.sort_by(|a, b| (b.1[1] + b.1[2] + b.1[3] + b.1[4]).total_cmp(&(a.1[1] + a.1[2] + a.1[3] + a.1[4])));
    println!("\n== etapas de cada chamada (decode, ms por chamada; sincronizadas à parte) ==");
    println!("{:>8} {:>8} {:>8} {:>8} {:>8} {:>8}", "entrada", "saida", "subir x", "alocar z", "kernel", "baixar z");
    let mut soma = [0.0f64; 4];
    for ((e, s), v) in &etapas {
        let c = v[0];
        println!("{e:>8} {s:>8} {:>8.3} {:>8.3} {:>8.3} {:>8.3}", v[1] / c, v[2] / c, v[3] / c, v[4] / c);
        for i in 0..4 {
            soma[i] += v[i + 1] / n as f64;
        }
    }
    println!("por token: subir {:.1} ms · alocar {:.1} ms · kernel {:.1} ms · baixar {:.1} ms", soma[0], soma[1], soma[2], soma[3]);

    // 1c) largura da entrada: o 1536 é anômalo?
    println!("\n== varredura da entrada (saída 24576, bf16, 30 repetições) ==");
    for e in [1024usize, 1536, 2048, 3072] {
        let s = 24576;
        let w: Vec<u16> = (0..e * s).map(|i| half::bf16::from_f32(((i % 97) as f32 - 48.0) * 1e-3).to_bits()).collect();
        let l = Linear { entrada: e, saida: s, formato: Formato::Bf16(Arc::new(w)), srq_entrada: 0.0, srq_saida: 0.0 };
        let x = vec![0.01f32; e];
        for _ in 0..5 {
            gpu.linear(&x, 1, &l);
        }
        let t = Instant::now();
        for _ in 0..30 {
            gpu.linear(&x, 1, &l);
        }
        let ms = t.elapsed().as_secs_f64() * 1000.0 / 30.0;
        println!("{e:>8} × {s}: {ms:>7.3} ms · {:>6.1} GB/s", (e * s * 2) as f64 / (ms / 1000.0) / 1e9);
    }

    // 2) cada forma isolada (bf16), repetida
    println!("\n== cada forma isolada (pesos bf16 aleatórios, 50 repetições) ==");
    let mut formas: Vec<(usize, usize)> = linhas.iter().map(|((e, s, _, _), _)| (*e, *s)).collect();
    formas.insert(0, (128, 16)); // 3) o piso
    formas.sort();
    formas.dedup();
    // só formas que o gemv aceita isoladas (saída múltipla de 16, entrada de 128)
    formas.retain(|(e, s)| e % 128 == 0 && s % 16 == 0);
    for (e, s) in formas {
        let w: Vec<u16> = (0..e * s).map(|i| half::bf16::from_f32(((i % 97) as f32 - 48.0) * 1e-3).to_bits()).collect();
        let l = Linear { entrada: e, saida: s, formato: Formato::Bf16(Arc::new(w)), srq_entrada: 0.0, srq_saida: 0.0 };
        let x = vec![0.01f32; e];
        for _ in 0..5 {
            gpu.linear(&x, 1, &l);
        }
        let t = Instant::now();
        for _ in 0..50 {
            gpu.linear(&x, 1, &l);
        }
        let ms = t.elapsed().as_secs_f64() * 1000.0 / 50.0;
        let gb_s = (e * s * 2) as f64 / (ms / 1000.0) / 1e9;
        println!("{e:>8} × {s:>8}: {ms:>7.3} ms/chamada · {gb_s:>6.1} GB/s de pesos lidos{}", if (e, s) == (128, 16) { "   ← piso (custo fixo)" } else { "" });
    }
    Ok(())
}
