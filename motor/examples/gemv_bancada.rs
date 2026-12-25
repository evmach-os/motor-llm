//! Bancada do gemv residente: cada forma de matriz do Gemma 4 E2B × variantes de tile (BM × BK) e de
//! split-K (S). 200 chamadas enfileiradas, uma espera só — o tempo é do kernel, sem logística.
//!
//!   cargo run --release -p motor --example gemv_bancada
//!
//! Imprime GB/s de pesos lidos (bf16) por variante (melhor de 3 rodadas, depois de aquecer) e a melhor
//! de cada forma.

use motor::comum::{Formato, Linear};
use motor::gpu::Gpu;
use motor::residente::teste;
use std::sync::Arc;
use std::time::Instant;

fn main() -> anyhow::Result<()> {
    let g = Gpu::novo()?;
    // (entrada, saída, o que é)
    let formas = [
        (1536usize, 2560usize, "qkv (janela)"),
        (1536, 5120, "qkv (global)"),
        (2048, 1536, "o (janela)"),
        (4096, 1536, "o (global)"),
        (1536, 12288, "gate+up (estreito)"),
        (1536, 24576, "gate+up (largo)"),
        (6144, 1536, "down (estreito)"),
        (12288, 1536, "down (largo)"),
        (1536, 256, "PLE porta"),
        (256, 1536, "PLE projeção"),
        (1536, 8960, "PLE do modelo"),
        (1536, 262144, "cabeça"),
    ];
    let variantes: [(usize, usize, usize); 9] =
        [(16, 128, 1), (16, 256, 1), (8, 256, 1), (8, 512, 1), (8, 256, 2), (8, 512, 2), (8, 256, 4), (8, 512, 4), (8, 256, 8)];
    let partes = teste::novo_buf(8 * 262144)?;
    println!("{:>8} {:>8} {:<20} {}", "entrada", "saida", "", variantes.map(|(m, k, s)| format!("{m}×{k}/{s}")).join("  "));
    for (e, s, nome) in formas {
        let w: Vec<u16> = (0..e * s).map(|i| half::bf16::from_f32(((i % 97) as f32 - 48.0) * 1e-3).to_bits()).collect();
        let l = Linear { entrada: e, saida: s, formato: Formato::Bf16(Arc::new(w)), srq_entrada: 0.0, srq_saida: 0.0 };
        let x = teste::novo_buf(e)?;
        teste::subir(&g, x.p(), &vec![0.01f32; e])?;
        let z = teste::novo_buf(s)?;
        let mut ref_y: Option<Vec<f32>> = None;
        let mut linha = String::new();
        let mut melhor = (f64::MAX, (0, 0, 0));
        for v in variantes {
            let (bm, bk, sk) = v;
            if s % bm != 0 || e % (bk * sk) != 0 || s * sk > 8 * 262144 {
                linha += &format!("{:>10}", "-");
                continue;
            }
            // aquecimento longo: a placa precisa estar no clock de trabalho (P2) antes de medir
            for _ in 0..100 {
                teste::gemv_g(&g, z.p(), &l, x.p(), v, partes.p())?;
            }
            teste::esperar(&g)?;
            // confere contra a variante base
            let mut y = vec![0.0f32; s];
            teste::baixar(&g, &mut y, z.p())?;
            match &ref_y {
                None => ref_y = Some(y),
                Some(r) => {
                    let dif = r.iter().zip(&y).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
                    let esc = r.iter().map(|a| a.abs()).fold(0.0f32, f32::max).max(1e-12);
                    assert!(dif / esc < 1e-4, "{e}×{s} {v:?}: diverge {:.2e}", dif / esc);
                }
            }
            // melhor de 3 rodadas de 200
            let n = 200;
            let mut ms = f64::MAX;
            for _ in 0..3 {
                let t = Instant::now();
                for _ in 0..n {
                    teste::gemv_g(&g, z.p(), &l, x.p(), v, partes.p())?;
                }
                teste::esperar(&g)?;
                ms = ms.min(t.elapsed().as_secs_f64() * 1000.0 / n as f64);
            }
            if ms < melhor.0 {
                melhor = (ms, v);
            }
            linha += &format!("{:>10}", format!("{:.0}", (e * s * 2) as f64 / (ms / 1000.0) / 1e9));
        }
        println!("{e:>8} {s:>8} {nome:<20} {linha}   melhor {:?} {:.3} ms", melhor.1, melhor.0);
    }
    println!("(valores em GB/s de pesos lidos)");
    Ok(())
}
