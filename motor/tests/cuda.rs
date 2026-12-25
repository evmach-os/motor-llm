//! Cada kernel da GPU nativa contra a função da CPU que ele substitui. Sem placa NVIDIA, o teste avisa e passa.

#![cfg(feature = "cuda")]

use motor::comum::{Calculo, Cpu, Formato, Linear};
use motor::gpu::Gpu;
use std::sync::Arc;

fn gpu() -> Option<Gpu> {
    if motor::placas().is_empty() {
        eprintln!("AVISO: sem placa NVIDIA compatível; testes da GPU pulados");
        return None;
    }
    Some(Gpu::novo(0).expect("abrir a placa 0"))
}

/// Pseudoaleatório determinístico em [-1, 1).
fn dados(n: usize, semente: u64) -> Vec<f32> {
    let mut s = semente.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    (0..n)
        .map(|_| {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            ((s >> 40) as f32 / (1u64 << 24) as f32) * 2.0 - 1.0
        })
        .collect()
}

fn erro_rel(a: &[f32], b: &[f32]) -> f32 {
    let d: f32 = a.iter().zip(b).map(|(x, y)| (x - y) * (x - y)).sum::<f32>().sqrt();
    d / b.iter().map(|y| y * y).sum::<f32>().sqrt().max(1e-12)
}

fn linear(formato: &str, entrada: usize, saida: usize, semente: u64) -> Linear {
    let w = dados(entrada * saida, semente);
    let formato = match formato {
        "f32" => Formato::F32(w),
        "bf16" => Formato::Bf16(Arc::new(w.iter().map(|v| (v.to_bits() >> 16) as u16).collect())),
        "q8" => {
            let (d, e) = motor::comum::quantizar_q8(saida, entrada, |r, c| w[r * entrada + c]);
            Formato::Q8 { dados: Arc::new(d), escalas: Arc::new(e) }
        }
        "q6" => {
            let (d, e) = motor::formatos::quantizar_q6(saida, entrada, |r, c| w[r * entrada + c]);
            Formato::Q6 { dados: Arc::new(d), escalas: Arc::new(e) }
        }
        _ => unreachable!(),
    };
    Linear { entrada, saida, formato, srq_entrada: 0.0, srq_saida: 0.0 }
}

#[test]
fn linear_gemv_e_gemm_batem_com_a_cpu() {
    let Some(g) = gpu() else { return };
    for formato in ["f32", "bf16", "q8", "q6"] {
        for &(entrada, saida) in &[(1024, 2048), (1536, 256), (12288, 1536), (64, 1000)] {
            let l = linear(formato, entrada, saida, (entrada + saida) as u64);
            for t in [1usize, 3, 70] {
                let x = dados(t * entrada, 7 + t as u64);
                let cpu = Cpu.linear(&x, t, &l);
                let placa = g.linear(&x, t, &l);
                let e = erro_rel(&placa, &cpu);
                println!("{formato} {entrada}×{saida} t={t}: erro {e:.2e}");
                assert!(e < 1e-5, "{formato} {entrada}×{saida} t={t}: erro {e:.2e}");
            }
        }
    }
}

#[test]
fn lineares_fundidas_batem_com_separadas() {
    let Some(g) = gpu() else { return };
    let (a, b) = (linear("bf16", 1536, 512, 1), linear("bf16", 1536, 256, 2));
    let x = dados(2 * 1536, 3);
    let fundidas = g.lineares(&x, 2, &[&a, &b]);
    let (ca, cb) = (Cpu.linear(&x, 2, &a), Cpu.linear(&x, 2, &b));
    assert!(erro_rel(&fundidas[0], &ca) < 1e-5);
    assert!(erro_rel(&fundidas[1], &cb) < 1e-5);
    let (a, b) = (linear("q6", 1536, 512, 1), linear("q6", 1536, 256, 2));
    let fundidas = g.lineares(&x, 2, &[&a, &b]);
    assert!(erro_rel(&fundidas[0], &Cpu.linear(&x, 2, &a)) < 1e-5);
    assert!(erro_rel(&fundidas[1], &Cpu.linear(&x, 2, &b)) < 1e-5);
}

/// O cache compacto na placa: gravado pelo kernel (em duas levas, a segunda com a posição lida da placa e depois de crescer) e
/// lido pela atenção, dá o mesmo que o `Cache` da CPU no mesmo formato.
#[test]
fn cache_compacto_bate_com_a_cpu() {
    use motor::formatos::Cache;
    let Some(g) = gpu() else { return };
    for f in motor::FormatoCache::TODOS {
        for &(d, nkv, janela) in &[(256usize, 1usize, Some(64usize)), (512, 1, None), (64, 2, None)] {
            let (nq, total, por_pos) = (8usize, 300usize, nkv * d);
            let (k, v) = (dados(total * por_pos, 21), dados(total * por_pos, 22));
            let (mut kc, mut vc) = (Cache::novo(f), Cache::novo(f));
            kc.acrescentar(&k);
            vc.acrescentar(&v);
            let gravar = |x: &[f32]| {
                let antes = 200;
                let (r, bp) = (g.buf(antes * por_pos).unwrap(), g.buf(4).unwrap());
                let kv = g.kv(f, 256, por_pos).unwrap();
                if f == motor::FormatoCache::F32 {
                    let grande = g.kv_crescer(&kv, 256, 512).unwrap();
                    g.subir(grande.p(), x).unwrap();
                    g.esperar().unwrap();
                    return grande;
                }
                g.subir(r.p, &x[..antes * por_pos]).unwrap();
                g.r_kv_gravar(&kv, r.p, (antes, nkv, d), (0, 0)).unwrap();
                let grande = g.kv_crescer(&kv, antes, 512).unwrap();
                g.subir(r.p, &x[antes * por_pos..]).unwrap();
                g.subir(bp.p, &[antes as f32, 0.0, 0.0, 0.0]).unwrap();
                g.r_kv_gravar(&grande, r.p, (total - antes, nkv, d), (bp.p, 0)).unwrap();
                g.esperar().unwrap();
                grande
            };
            let (bk, bv) = (gravar(&k), gravar(&v));
            assert_eq!(bk.bytes() as u64, f.bytes((512 * por_pos) as u64));
            let escala = 0.2;
            for t in [1usize, 5] {
                let q = dados(t * nq * d, 23);
                let cpu = motor::comum::atencao_cache(&q, t, total - t, (nq, nkv, d), &kc, &vc, janela, escala);
                let (bq, bo) = (g.buf(q.len()).unwrap(), g.buf(q.len()).unwrap());
                g.subir(bq.p, &q).unwrap();
                g.r_atencao_lote_kv(bo.p, bq.p, (&bk, &bv), (nq, nkv, d), t, total - t, janela.unwrap_or(0), escala).unwrap();
                let mut o = vec![0.0; q.len()];
                g.baixar(&mut o, bo.p).unwrap();
                let e = erro_rel(&o, &cpu);
                assert!(e < 1e-5, "{f:?} d={d} lote t={t}: {e:.2e}");
                if t == 1 {
                    let partes = 4;
                    let (pa, pm, bf) = (g.buf(nq * partes * d).unwrap(), g.buf(nq * partes * 2).unwrap(), g.buf(4).unwrap());
                    g.subir(bf.p, &[janela.map_or(0, |w| total - w) as f32, total as f32, 0.0, 0.0]).unwrap();
                    g.r_atencao_kv(bo.p, bq.p, (&bk, &bv), (nq, nkv, d), bf.p, escala, partes, (pa.p, pm.p)).unwrap();
                    g.baixar(&mut o, bo.p).unwrap();
                    let e = erro_rel(&o, &cpu);
                    assert!(e < 1e-5, "{f:?} d={d} decode: {e:.2e}");
                }
            }
        }
    }
}

#[test]
fn normas_rope_e_elementos_batem_com_a_cpu() {
    let Some(g) = gpu() else { return };
    let (linhas, n, eps) = (3, 1536, 1e-6f32);
    let (x, r, w) = (dados(linhas * n, 1), dados(linhas * n, 2), dados(n, 3));
    let (bx, br, bw, by) = (g.buf(linhas * n).unwrap(), g.buf(linhas * n).unwrap(), g.buf(n).unwrap(), g.buf(linhas * n).unwrap());
    g.subir(bx.p, &x).unwrap();
    g.subir(br.p, &r).unwrap();
    g.subir(bw.p, &w).unwrap();

    // rmsnorm com pré-escala
    g.r_rmsnorm(by.p, bx.p, bw.p, linhas, n, eps, 0.5).unwrap();
    let mut y = vec![0.0; linhas * n];
    g.baixar(&mut y, by.p).unwrap();
    let xa: Vec<f32> = x.iter().map(|v| v * 0.5).collect();
    let cpu = motor::ops::rmsnorm(&xa, &w, eps);
    assert!(erro_rel(&y, &cpu) < 1e-6, "rmsnorm");

    // residual + pós-norma
    g.r_somar_norma(bx.p, br.p, bw.p, linhas, n, eps, 2.0).unwrap();
    g.baixar(&mut y, bx.p).unwrap();
    let rn = motor::ops::rmsnorm(&r, &w, eps);
    let cpu: Vec<f32> = x.iter().zip(&rn).map(|(a, b)| (a + b) * 2.0).collect();
    assert!(erro_rel(&y, &cpu) < 1e-6, "somar_norma");

    // gelu · u com passos
    let (gg, uu) = (dados(2 * 300, 4), dados(2 * 500, 5));
    let (bg, bu, bo) = (g.buf(600).unwrap(), g.buf(1000).unwrap(), g.buf(600).unwrap());
    g.subir(bg.p, &gg).unwrap();
    g.subir(bu.p, &uu).unwrap();
    g.r_gelu_mul(bo.p, (bg.p, 300), (bu.p, 500), 2, 300).unwrap();
    let mut o = vec![0.0; 600];
    g.baixar(&mut o, bo.p).unwrap();
    let cpu: Vec<f32> = (0..600).map(|i| motor::ops::gelu_tanh(gg[(i / 300) * 300 + i % 300]) * uu[(i / 300) * 500 + i % 300]).collect();
    assert!(erro_rel(&o, &cpu) < 1e-6, "gelu_mul");

    // norma + RoPE por cabeça (rotate_half), com a posição lida da placa
    let (cab, d, pos) = (4usize, 256usize, 37usize);
    let xh = dados(cab * d, 6);
    let wh = dados(d, 7);
    let inv: Vec<f32> = (0..d / 2).map(|j| 1.0 / 10000f32.powf(2.0 * j as f32 / d as f32)).collect();
    let (bxh, bwh, binv, bpos, bk) = (g.buf(cab * d).unwrap(), g.buf(d).unwrap(), g.buf(d / 2).unwrap(), g.buf(4).unwrap(), g.buf(64 * cab * d).unwrap());
    g.subir(bxh.p, &xh).unwrap();
    g.subir(bwh.p, &wh).unwrap();
    g.subir(binv.p, &inv).unwrap();
    g.subir(bpos.p, &[pos as f32, 0.0, 0.0, 0.0]).unwrap();
    g.r_norma_rope(bk.p, bxh.p, cab * d, bwh.p, binv.p, (1, cab, d), eps, (bpos.p, 0, true)).unwrap();
    let mut linha = vec![0.0; cab * d];
    g.baixar(&mut linha, mais(bk.p, pos * cab * d)).unwrap();
    let mut cpu = Vec::new();
    for c in 0..cab {
        let n = motor::ops::rmsnorm(&xh[c * d..(c + 1) * d], &wh, eps);
        let m = d / 2;
        let mut r = vec![0.0; d];
        for j in 0..m {
            let (s, co) = (pos as f32 * inv[j]).sin_cos();
            r[j] = n[j] * co - n[j + m] * s;
            r[j + m] = n[j + m] * co + n[j] * s;
        }
        cpu.extend(r);
    }
    assert!(erro_rel(&linha, &cpu) < 1e-5, "norma_rope: {:.2e}", erro_rel(&linha, &cpu));
}

use motor::gpu::mais;

#[test]
fn atencao_decode_e_lote_batem_com_a_cpu() {
    let Some(g) = gpu() else { return };
    for &(d, janela) in &[(256usize, Some(64usize)), (512, None)] {
        let (nq, nkv, pos_total) = (8usize, 1usize, 300usize);
        let kc = dados(pos_total * nkv * d, 11);
        let vc = dados(pos_total * nkv * d, 12);
        let (bk, bv) = (g.buf(kc.len()).unwrap(), g.buf(vc.len()).unwrap());
        g.subir(bk.p, &kc).unwrap();
        g.subir(bv.p, &vc).unwrap();
        // decode: a última posição
        let q = dados(nq * d, 13);
        let p = pos_total - 1;
        let cpu = motor::comum::atencao(&q, 1, p, (nq, nkv, d), &kc, &vc, janela, 1.0);
        let (bq, bo, bf) = (g.buf(nq * d).unwrap(), g.buf(nq * d).unwrap(), g.buf(4).unwrap());
        let ini = janela.map(|w| (p + 1).saturating_sub(w)).unwrap_or(0);
        g.subir(bq.p, &q).unwrap();
        g.subir(bf.p, &[ini as f32, (p + 1) as f32, 0.0, 0.0]).unwrap();
        for partes in [1usize, 4, 16] {
            let (pa, pm) = (g.buf(nq * partes * d).unwrap(), g.buf(nq * partes * 2).unwrap());
            g.r_atencao(bo.p, bq.p, bk.p, bv.p, (nq, nkv, d), bf.p, 1.0, partes, (pa.p, pm.p)).unwrap();
            let mut o = vec![0.0; nq * d];
            g.baixar(&mut o, bo.p).unwrap();
            let e = erro_rel(&o, &cpu);
            assert!(e < 1e-5, "atenção decode d={d} partes={partes}: {e:.2e}");
        }
        // lote: 5 queries nas posições 295..300
        let t = 5;
        let ql = dados(t * nq * d, 14);
        let cpu = motor::comum::atencao(&ql, t, pos_total - t, (nq, nkv, d), &kc, &vc, janela, 1.0);
        let (bql, bol) = (g.buf(t * nq * d).unwrap(), g.buf(t * nq * d).unwrap());
        g.subir(bql.p, &ql).unwrap();
        g.r_atencao_lote(bol.p, bql.p, bk.p, bv.p, (nq, nkv, d), t, pos_total - t, janela.unwrap_or(0), 1.0).unwrap();
        let mut o = vec![0.0; t * nq * d];
        g.baixar(&mut o, bol.p).unwrap();
        let e = erro_rel(&o, &cpu);
        assert!(e < 1e-5, "atenção em lote d={d}: {e:.2e}");
    }
}
