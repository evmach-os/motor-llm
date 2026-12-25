//! A linear na GPU (cutile) contra a da CPU, em formas e formatos que os três modelos usam.
//! Só roda com `MOTOR_DISPOSITIVO=gpu` (o `rodar.ps1 -Dispositivo gpu` define); senão passa sem testar.

use motor::comum::{Calculo, Cpu, Formato, Linear};
use motor::gpu::Gpu;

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

#[test]
fn linear_f32_gpu_igual_cpu() {
    let Some(gpu) = com_gpu() else { return };
    // (tokens, entrada, saida): decode (1), prefill curto, não múltiplo de 16, saída estreita (porta), larga
    // t = 1 com entrada múltipla de 128 vai pelo gemv; o resto, pelo gemm
    for (i, &(t, entrada, saida)) in
        [(1, 64, 48), (1, 2048, 16), (1, 7680, 2048), (5, 128, 32), (17, 2048, 16), (3, 1024, 2048), (33, 512, 7680)].iter().enumerate()
    {
        let w = dados(saida * entrada, 10 + i as u64);
        let x = dados(t * entrada, 100 + i as u64);
        let l = Linear { entrada, saida, formato: Formato::F32(w), srq_entrada: 0.0, srq_saida: 0.0 };
        let (c, g) = (Cpu.linear(&x, t, &l), gpu.linear(&x, t, &l));
        let e = erro_rel(&g, &c);
        println!("t={t:>2} entrada={entrada:>4} saida={saida:>4}: erro relativo {e:.2e}");
        assert!(e < 1e-5, "GPU diverge da CPU: {e:.2e}");
        // segunda chamada: peso já residente
        assert_eq!(gpu.linear(&x, t, &l), g);
    }
}

#[test]
fn linear_inteira_com_srq_gpu_igual_cpu() {
    let Some(gpu) = com_gpu() else { return };
    // inteiros empacotados do Gemma: 8, 4 e 2 bits, com escala por linha e SRQ na entrada/saída
    for &bits in &[8u8, 4, 2] {
        let (t, entrada, saida) = (3, 256, 64);
        let bytes_linha = entrada * bits as usize / 8;
        let dados_brutos: Vec<u8> = dados(saida * bytes_linha, bits as u64).iter().map(|v| ((v + 1.0) * 127.0) as u8).collect();
        let escala: Vec<f32> = (0..saida).map(|o| 0.01 + o as f32 * 1e-4).collect();
        let l = Linear { entrada, saida, formato: Formato::Int { bits, dados: dados_brutos, escala }, srq_entrada: 0.02, srq_saida: 0.05 };
        let x = dados(t * entrada, 7);
        let (c, g) = (Cpu.linear(&x, t, &l), gpu.linear(&x, t, &l));
        // com SRQ a saída é arredondada numa grade: comparamos quantos valores caem no mesmo degrau
        let iguais = c.iter().zip(&g).filter(|(a, b)| (*a - *b).abs() < 1e-6).count();
        println!("int{bits}: {iguais}/{} valores no mesmo degrau da grade", c.len());
        assert!(iguais as f32 >= 0.99 * c.len() as f32, "int{bits}: só {iguais}/{} iguais", c.len());
    }
}

#[test]
fn lineares_fundidas_gpu_igual_cpu() {
    let Some(gpu) = com_gpu() else { return };
    // como q/k/v/porta do LFM3: mesma entrada, saídas de tamanhos diferentes (inclusive 16)
    let entrada = 2048;
    let saidas = [2048usize, 512, 512, 16];
    let ls: Vec<Linear> = saidas
        .iter()
        .enumerate()
        .map(|(i, &s)| Linear { entrada, saida: s, formato: Formato::F32(dados(s * entrada, 50 + i as u64)), srq_entrada: 0.0, srq_saida: 0.0 })
        .collect();
    let refs: Vec<&Linear> = ls.iter().collect();
    for t in [1usize, 7] {
        let x = dados(t * entrada, 60 + t as u64);
        let g = gpu.lineares(&x, t, &refs);
        for (i, l) in ls.iter().enumerate() {
            let e = erro_rel(&g[i], &Cpu.linear(&x, t, l));
            println!("fundida t={t} parte {i} ({}×{entrada}): erro relativo {e:.2e}", l.saida);
            assert!(e < 1e-5, "parte {i} diverge: {e:.2e}");
        }
    }
}

#[test]
fn lineares_inteiras_fundidas_com_srq_gpu_igual_cpu() {
    let Some(gpu) = com_gpu() else { return };
    // como q/k/v do Gemma: inteiros de 4 bits, MESMA escala de SRQ na entrada, escalas de saída diferentes
    let entrada = 256;
    let ls: Vec<Linear> = [(64usize, 0.05f32), (32, 0.03), (32, 0.07)]
        .iter()
        .enumerate()
        .map(|(i, &(saida, srq_saida))| Linear {
            entrada,
            saida,
            formato: Formato::Int {
                bits: 4,
                dados: dados(saida * entrada / 2, 70 + i as u64).iter().map(|v| ((v + 1.0) * 127.0) as u8).collect(),
                escala: (0..saida).map(|o| 0.01 + o as f32 * 1e-4).collect(),
            },
            srq_entrada: 0.02,
            srq_saida,
        })
        .collect();
    let refs: Vec<&Linear> = ls.iter().collect();
    let x = dados(3 * entrada, 80);
    let g = gpu.lineares(&x, 3, &refs);
    for (i, l) in ls.iter().enumerate() {
        let c = Cpu.linear(&x, 3, l);
        let iguais = c.iter().zip(&g[i]).filter(|(a, b)| (*a - *b).abs() < 1e-6).count();
        println!("fundida int4+SRQ parte {i}: {iguais}/{} no mesmo degrau", c.len());
        assert!(iguais as f32 >= 0.99 * c.len() as f32);
    }
}

/// Pesos bf16 (os bits em u16): 1 token (gemv_bf16), vários (gemm_bf16) e fundidas (q/k/v em bf16).
#[test]
fn linear_bf16_gpu_igual_cpu() {
    let Some(gpu) = com_gpu() else { return };
    let bf16 = |n: usize, s: u64| -> std::sync::Arc<Vec<u16>> {
        std::sync::Arc::new(dados(n, s).iter().map(|v| half::bf16::from_f32(*v).to_bits()).collect())
    };
    // (1, 12288, 1536) e (1, 4096, 1536): as formas do down_proj e do o_proj do Gemma 4 (entrada longa, saída estreita)
    for (i, &(t, entrada, saida)) in
        [(1usize, 2048usize, 512usize), (1, 7680, 2048), (1, 12288, 1536), (1, 4096, 1536), (9, 1024, 4096)].iter().enumerate()
    {
        let l = Linear { entrada, saida, formato: Formato::Bf16(bf16(saida * entrada, 90 + i as u64)), srq_entrada: 0.0, srq_saida: 0.0 };
        let x = dados(t * entrada, 95 + i as u64);
        let e = erro_rel(&gpu.linear(&x, t, &l), &Cpu.linear(&x, t, &l));
        println!("bf16 t={t:>2} entrada={entrada:>4} saida={saida:>4}: erro relativo {e:.2e}");
        assert!(e < 1e-5, "bf16 diverge: {e:.2e}");
    }
    let ls: Vec<Linear> = [2048usize, 512, 512]
        .iter()
        .enumerate()
        .map(|(i, &s)| Linear { entrada: 1536, saida: s, formato: Formato::Bf16(bf16(s * 1536, 100 + i as u64)), srq_entrada: 0.0, srq_saida: 0.0 })
        .collect();
    let refs: Vec<&Linear> = ls.iter().collect();
    for t in [1usize, 5] {
        let x = dados(t * 1536, 110 + t as u64);
        let g = gpu.lineares(&x, t, &refs);
        for (i, l) in ls.iter().enumerate() {
            let e = erro_rel(&g[i], &Cpu.linear(&x, t, l));
            println!("bf16 fundida t={t} parte {i}: erro relativo {e:.2e}");
            assert!(e < 1e-5);
        }
    }
}

#[test]
fn cabeca_amarrada_gpu_igual_cpu() {
    let Some(gpu) = com_gpu() else { return };
    let (entrada, saida) = (1024, 4096);
    let w = dados(saida * entrada, 3);
    let h = dados(entrada, 4);
    let e = erro_rel(&gpu.matriz(&h, 1, &w, entrada, saida), &Cpu.matriz(&h, 1, &w, entrada, saida));
    println!("cabeça {saida}×{entrada}: erro relativo {e:.2e}");
    assert!(e < 1e-5);
}
