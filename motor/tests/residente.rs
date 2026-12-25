//! Cada kernel do forward residente (`motor::residente`) contra a função da CPU que ele substitui,
//! nas formas do Gemma 4 E2B. Só roda com `MOTOR_DISPOSITIVO=gpu`; senão passa sem testar.
//! Tolerância 1e-5 (erro relativo pela norma): a conta é a mesma em f32, muda a ordem das somas.

use motor::comum::{Formato, Linear, atencao, inv_freq_cauda_zerada};
use motor::gpu::Gpu;
use motor::ops;
use motor::residente::{teste, testar};

fn dados(n: usize, semente: u64) -> Vec<f32> {
    let mut s = semente.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    (0..n)
        .map(|_| {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((s >> 40) as f32 / (1u64 << 24) as f32) * 2.0 - 1.0
        })
        .collect()
}

fn erro_rel(a: &[f32], b: &[f32]) -> f32 {
    assert_eq!(a.len(), b.len());
    let d: f32 = a.iter().zip(b).map(|(x, y)| (x - y) * (x - y)).sum::<f32>().sqrt();
    d / b.iter().map(|y| y * y).sum::<f32>().sqrt().max(1e-12)
}

fn com_gpu() -> Option<Gpu> {
    if std::env::var("MOTOR_DISPOSITIVO").as_deref() != Ok("gpu") {
        println!("MOTOR_DISPOSITIVO != gpu — teste da GPU pulado");
        return None;
    }
    Some(Gpu::novo().expect("abrir a GPU"))
}

fn conferir(nome: &str, gpu: &[f32], cpu: &[f32]) {
    let e = erro_rel(gpu, cpu);
    println!("{nome:<40} erro relativo {e:.2e}");
    assert!(e < 1e-5, "{nome}: {e:.2e}");
}

#[test]
fn kernels_residentes_iguais_a_cpu() {
    let Some(g) = com_gpu() else { return };
    let eps = 1e-6f32;

    // gemv bf16 e f32
    for (i, &(e, s)) in [(1536usize, 2560usize), (256, 1536), (12288, 1536), (1536, 256)].iter().enumerate() {
        let w = dados(e * s, 1 + i as u64);
        let x = dados(e, 50 + i as u64);
        let cpu = ops::linear(&x, 1, &w, e, s);
        let l = Linear { entrada: e, saida: s, formato: Formato::F32(w.clone()), srq_entrada: 0.0, srq_saida: 0.0 };
        let y = testar(&g, &[&x], s, |g, z, p| teste::gemv(g, z, &l, p[0])).unwrap();
        conferir(&format!("gemv f32 {e}×{s}"), &y, &cpu);
        let b: Vec<u16> = w.iter().map(|v| half::bf16::from_f32(*v).to_bits()).collect();
        let wb: Vec<f32> = b.iter().map(|v| half::bf16::from_bits(*v).to_f32()).collect();
        let cpu_b = ops::linear(&x, 1, &wb, e, s);
        let lb = Linear { entrada: e, saida: s, formato: Formato::Bf16(std::sync::Arc::new(b)), srq_entrada: 0.0, srq_saida: 0.0 };
        let y = testar(&g, &[&x], s, |g, z, p| teste::gemv(g, z, &lb, p[0])).unwrap();
        conferir(&format!("gemv bf16 {e}×{s}"), &y, &cpu_b);
    }

    // rmsnorm: 1 linha de 1536; 35 linhas de 256 com pré-escala (PLE)
    for &(linhas, n, a) in &[(1usize, 1536usize, 1.0f32), (35, 256, 1536f32.powf(-0.5))] {
        let x = dados(linhas * n, 7);
        let w = dados(n, 8);
        let xa: Vec<f32> = x.iter().map(|v| v * a).collect();
        let cpu = ops::rmsnorm(&xa, &w, eps);
        let y = testar(&g, &[&x, &w], linhas * n, |g, y, p| teste::rmsnorm(g, y, p[0], p[1], linhas, n, eps, a)).unwrap();
        conferir(&format!("rmsnorm {linhas}×{n} (a={a:.4})"), &y, &cpu);
    }

    // residual com pós-norma e escalar
    {
        let n = 1536;
        let (x, r, w) = (dados(n, 9), dados(n, 10), dados(n, 11));
        let s = 0.73f32;
        let mut cpu = x.clone();
        ops::somar_em(&mut cpu, &ops::rmsnorm(&r, &w, eps));
        cpu.iter_mut().for_each(|v| *v *= s);
        let y = testar(&g, &[&x, &r, &w], n, |g, y, p| {
            teste::copiar(g, y, p[0], n)?;
            teste::somar_norma(g, y, p[1], p[2], n, eps, s)
        })
        .unwrap();
        conferir("somar_norma 1536", &y, &cpu);
    }

    // norma + RoPE por cabeça (q: 8 × 256 e 8 × 512, RoPE parcial com cauda zerada), posição 37
    for &(cab, d, fator) in &[(8usize, 256usize, 1.0f64), (8, 512, 0.25), (1, 512, 0.25)] {
        let x = dados(cab * d, 12);
        let w = dados(d, 13);
        let inv = inv_freq_cauda_zerada(10_000.0, d, fator);
        let pos = 37usize;
        let (sn, cs): (Vec<f32>, Vec<f32>) = inv.iter().map(|f| (pos as f32 * f).sin_cos()).unzip();
        let mut cpu = ops::rmsnorm(&x, &w, eps);
        ops::rope_cabecas(&mut cpu, 1, cab, d, pos, &inv);
        // linha 0 de um destino de 1 linha (o q) …
        let zero = [0.0f32; 4];
        let y = testar(&g, &[&x, &w, &cs, &sn, &zero], cab * d, |g, y, p| teste::norma_rope(g, y, p[0], p[1], p[2], p[3], cab, d, eps, (p[4], 1))).unwrap();
        conferir(&format!("norma_rope {cab}×{d}"), &y, &cpu);
        // … e a linha 5 de um destino de 8 linhas (o KV cache), com a linha lida da placa
        let linha = [5.0f32, 0.0, 0.0, 0.0];
        let y = testar(&g, &[&x, &w, &cs, &sn, &linha], 8 * cab * d, |g, y, p| teste::norma_rope(g, y, p[0], p[1], p[2], p[3], cab, d, eps, (p[4], 8)))
            .unwrap();
        conferir(&format!("norma_rope {cab}×{d} na linha 5"), &y[5 * cab * d..6 * cab * d], &cpu);
        assert!(y[..5 * cab * d].iter().chain(&y[6 * cab * d..]).all(|v| *v == 0.0), "norma_rope escreveu fora da linha");
    }

    // atenção de 1 token: global (d 512) e com janela (d 256), cache com folga além de `fim`
    for &(d, posicao, janela) in &[(512usize, 40usize, None), (256, 300, Some(128usize)), (256, 5, Some(512))] {
        let (nq, nkv) = (8usize, 1usize);
        let fim = posicao + 1;
        let cap = fim.div_ceil(64) * 64 + 64;
        let q = dados(nq * d, 20);
        let mut kc = dados(cap * nkv * d, 21);
        let mut vc = dados(cap * nkv * d, 22);
        // além de `fim` o cache da placa é zero (nunca escrito) — o teste faz igual
        kc[fim * nkv * d..].iter_mut().for_each(|v| *v = 0.0);
        vc[fim * nkv * d..].iter_mut().for_each(|v| *v = 0.0);
        let cpu = atencao(&q, 1, posicao, (nq, nkv, d), &kc[..fim * nkv * d], &vc[..fim * nkv * d], janela, 1.0);
        let ini = janela.map(|w| fim.saturating_sub(w)).unwrap_or(0);
        let faixa = [ini as f32, fim as f32, 0.0, 0.0];
        let y = testar(&g, &[&q, &kc, &vc, &faixa], nq * d, |g, o, p| teste::atencao(g, o, p[0], p[1], p[2], (nq, nkv, d), cap, p[3])).unwrap();
        conferir(&format!("atencao d={d} pos={posicao} janela={janela:?}"), &y, &cpu);
    }

    // GELU-tanh · u
    {
        let n = 12288;
        let (a, b) = (dados(n, 30), dados(n, 31));
        let a: Vec<f32> = a.iter().map(|v| v * 4.0).collect();
        let cpu: Vec<f32> = a.iter().zip(&b).map(|(x, y)| ops::gelu_tanh(*x) * y).collect();
        let y = testar(&g, &[&a, &b], n, |g, y, p| teste::gelu_mul(g, y, p[0], p[1], n)).unwrap();
        conferir("gelu_mul 12288", &y, &cpu);
    }

    // softcap
    {
        let n = 262144;
        let l: Vec<f32> = dados(n, 40).iter().map(|v| v * 60.0).collect();
        let cpu: Vec<f32> = l.iter().map(|v| (v / 30.0).tanh() * 30.0).collect();
        let y = testar(&g, &[&l], n, |g, y, p| {
            teste::copiar(g, y, p[0], n)?;
            teste::softcap(g, y, n, 30.0)
        })
        .unwrap();
        conferir("softcap 262144", &y, &cpu);
    }
}
