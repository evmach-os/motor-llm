//! As contas do TripoSR em dois lugares: CPU (a referência) e placa NVIDIA. O modelo (`mod.rs`) é escrito uma vez só.

use crate::ops;
use anyhow::Result;
use rayon::prelude::*;

/// Uma linear `y = x·Wᵀ + b`, com `w` `[saida, entrada]`.
pub struct Linear<T> {
    pub w: T,
    pub b: Option<T>,
    pub entrada: usize,
    pub saida: usize,
}

/// As operações da rede; `T` é onde os valores moram.
pub trait Conta {
    type T;
    fn subir(&self, v: Vec<f32>) -> Result<Self::T>;
    fn baixar(&self, t: &Self::T, n: usize) -> Result<Vec<f32>>;
    fn linear(&self, x: &Self::T, linhas: usize, l: &Linear<Self::T>) -> Result<Self::T>;
    /// LayerNorm por linha de `n`.
    fn norma(&self, x: &Self::T, linhas: usize, n: usize, w: &Self::T, b: &Self::T, eps: f32) -> Result<Self::T>;
    /// Atenção sem máscara: `q` `[nq, cab·d]`, `k` e `v` `[nk, cab·d]`, escala 1/√d.
    #[allow(clippy::too_many_arguments)]
    fn atencao(&self, q: &Self::T, k: &Self::T, v: &Self::T, nq: usize, nk: usize, cab: usize, d: usize) -> Result<Self::T>;
    fn gelu(&self, x: Self::T, n: usize) -> Result<Self::T>;
    fn silu(&self, x: Self::T, n: usize) -> Result<Self::T>;
    /// `x[..n] ⊙ gelu(x[n..])` em cada linha de `2n`.
    fn geglu(&self, x: &Self::T, linhas: usize, n: usize) -> Result<Self::T>;
    fn somar(&self, a: Self::T, b: &Self::T, linhas: usize, n: usize) -> Result<Self::T>;
    /// Os três planos `[3][lado][lado][c]` nos pontos (−1..1): `[n][larg]`, completado com zeros.
    fn amostrar(&self, planos: &Self::T, pontos: &[[f32; 3]], lado: usize, c: usize, larg: usize) -> Result<Self::T>;
}

pub struct Cpu;

/// O GELU exato (com erf), o do PyTorch por padrão.
fn gelu(v: f32) -> f32 {
    0.5 * v * (1.0 + libm::erff(v * std::f32::consts::FRAC_1_SQRT_2))
}

impl Conta for Cpu {
    type T = Vec<f32>;

    fn subir(&self, v: Vec<f32>) -> Result<Vec<f32>> {
        Ok(v)
    }

    fn baixar(&self, t: &Vec<f32>, n: usize) -> Result<Vec<f32>> {
        Ok(t[..n].to_vec())
    }

    fn linear(&self, x: &Vec<f32>, linhas: usize, l: &Linear<Vec<f32>>) -> Result<Vec<f32>> {
        // blocos de linhas que cabem no cache: cada linha de peso é usada em todas antes de sair dele
        const BLOCO: usize = 24;
        let (e, s) = (l.entrada, l.saida);
        let mut y = vec![0f32; linhas * s];
        y.par_chunks_mut(BLOCO * s).zip(x[..linhas * e].par_chunks(BLOCO * e)).for_each(|(y, x)| {
            for (o, w) in l.w.chunks_exact(e).enumerate() {
                let b = l.b.as_ref().map_or(0.0, |b| b[o]);
                for (y, x) in y.chunks_exact_mut(s).zip(x.chunks_exact(e)) {
                    y[o] = ops::dot(w, x) + b;
                }
            }
        });
        Ok(y)
    }

    fn norma(&self, x: &Vec<f32>, linhas: usize, n: usize, w: &Vec<f32>, b: &Vec<f32>, eps: f32) -> Result<Vec<f32>> {
        let mut y = vec![0f32; linhas * n];
        y.par_chunks_mut(n).zip(x.par_chunks(n)).for_each(|(y, x)| {
            let m = x.iter().sum::<f32>() / n as f32;
            let var = x.iter().map(|v| (v - m) * (v - m)).sum::<f32>() / n as f32;
            let inv = 1.0 / (var + eps).sqrt();
            for i in 0..n {
                y[i] = w[i] * ((x[i] - m) * inv) + b[i];
            }
        });
        Ok(y)
    }

    fn atencao(&self, q: &Vec<f32>, k: &Vec<f32>, v: &Vec<f32>, nq: usize, nk: usize, cab: usize, d: usize) -> Result<Vec<f32>> {
        // por cabeça, com K e V dela contíguos
        let separar = |m: &[f32]| -> Vec<f32> {
            let mut s = vec![0f32; nk * cab * d];
            s.par_chunks_mut(nk * d).enumerate().for_each(|(c, s)| {
                for (t, s) in s.chunks_exact_mut(d).enumerate() {
                    let i = (t * cab + c) * d;
                    s.copy_from_slice(&m[i..i + d]);
                }
            });
            s
        };
        let (k, v) = (separar(k), separar(v));
        let escala = 1.0 / (d as f32).sqrt();
        let mut o = vec![0f32; nq * cab * d];
        o.par_chunks_mut(cab * d).zip(q.par_chunks(cab * d)).for_each_init(
            || vec![0f32; nk],
            |p, (o, q)| {
                for c in 0..cab {
                    let q = &q[c * d..(c + 1) * d];
                    let mut maior = f32::NEG_INFINITY;
                    for (p, k) in p.iter_mut().zip(k[c * nk * d..].chunks_exact(d)) {
                        *p = ops::dot(q, k) * escala;
                        maior = maior.max(*p);
                    }
                    let mut soma = 0.0;
                    for p in p.iter_mut() {
                        *p = (*p - maior).exp();
                        soma += *p;
                    }
                    let o = &mut o[c * d..(c + 1) * d];
                    for (p, v) in p.iter().zip(v[c * nk * d..].chunks_exact(d)) {
                        let p = p / soma;
                        for (o, v) in o.iter_mut().zip(v) {
                            *o += p * v;
                        }
                    }
                }
            },
        );
        Ok(o)
    }

    fn gelu(&self, mut x: Vec<f32>, _: usize) -> Result<Vec<f32>> {
        x.par_iter_mut().for_each(|v| *v = gelu(*v));
        Ok(x)
    }

    fn silu(&self, mut x: Vec<f32>, _: usize) -> Result<Vec<f32>> {
        x.par_iter_mut().for_each(|v| *v = ops::silu(*v));
        Ok(x)
    }

    fn geglu(&self, x: &Vec<f32>, linhas: usize, n: usize) -> Result<Vec<f32>> {
        let mut y = vec![0f32; linhas * n];
        y.par_chunks_mut(n).zip(x.par_chunks(2 * n)).for_each(|(y, x)| {
            for i in 0..n {
                y[i] = x[i] * gelu(x[n + i]);
            }
        });
        Ok(y)
    }

    fn somar(&self, mut a: Vec<f32>, b: &Vec<f32>, _: usize, _: usize) -> Result<Vec<f32>> {
        a.par_iter_mut().zip(b).for_each(|(a, b)| *a += b);
        Ok(a)
    }

    fn amostrar(&self, planos: &Vec<f32>, pontos: &[[f32; 3]], lado: usize, c: usize, larg: usize) -> Result<Vec<f32>> {
        let mut y = vec![0f32; pontos.len() * larg];
        y.par_chunks_mut(larg).zip(pontos).for_each(|(y, q)| {
            for (plano, (u, v)) in [(q[0], q[1]), (q[0], q[2]), (q[1], q[2])].into_iter().enumerate() {
                let (fx, fy) = (((u + 1.0) * lado as f32 - 1.0) * 0.5, ((v + 1.0) * lado as f32 - 1.0) * 0.5);
                let (x0, y0) = (fx.floor(), fy.floor());
                let saida = &mut y[plano * c..(plano + 1) * c];
                for j in 0..4 {
                    let (xi, yi) = (x0 as i64 + (j & 1), y0 as i64 + (j >> 1));
                    let peso = (if j & 1 == 1 { fx - x0 } else { x0 + 1.0 - fx }) * (if j >> 1 == 1 { fy - y0 } else { y0 + 1.0 - fy });
                    if (0..lado as i64).contains(&xi) && (0..lado as i64).contains(&yi) {
                        let i = ((plano * lado + yi as usize) * lado + xi as usize) * c;
                        for (s, v) in saida.iter_mut().zip(&planos[i..i + c]) {
                            *s += peso * v;
                        }
                    }
                }
            }
        });
        Ok(y)
    }
}

#[cfg(feature = "cuda")]
pub use placa::Placa;

#[cfg(feature = "cuda")]
mod placa {
    use super::*;
    use crate::gpu::{Buf, Gpu, Modulo, args};
    use std::ffi::c_void;

    static FATBIN: &[u8] = include_bytes!("../../kernels/tresd.fatbin");

    pub struct Placa {
        // o módulo sai antes da placa
        m: Modulo,
        pub gpu: Gpu,
    }

    impl Placa {
        pub fn nova(indice: u32) -> Result<Self> {
            let gpu = Gpu::novo(indice)?;
            Ok(Self { m: gpu.modulo(FATBIN, &["t3_norma", "t3_ativar", "t3_geglu", "t3_somar", "t3_amostrar"])?, gpu })
        }

        fn ativar(&self, x: Buf, n: usize, modo: i32) -> Result<Buf> {
            self.gpu.lancar(self.m.f[1], (n.div_ceil(256) as u32, 1), 256, &mut args![x.p, n, modo])?;
            Ok(x)
        }

        fn mais(&self, y: Buf, b: &Buf, linhas: usize, n: usize, passo: usize) -> Result<Buf> {
            let (l, nn, p) = (linhas as i32, n as i32, passo as i32);
            self.gpu.lancar(self.m.f[3], ((linhas * n).div_ceil(256) as u32, 1), 256, &mut args![y.p, b.p, l, nn, p])?;
            Ok(y)
        }
    }

    impl Conta for Placa {
        type T = Buf;

        fn subir(&self, v: Vec<f32>) -> Result<Buf> {
            self.gpu.buf_de(&v)
        }

        fn baixar(&self, t: &Buf, n: usize) -> Result<Vec<f32>> {
            let mut v = vec![0f32; n];
            self.gpu.baixar(&mut v, t.p)?;
            Ok(v)
        }

        fn linear(&self, x: &Buf, linhas: usize, l: &Linear<Buf>) -> Result<Buf> {
            let y = self.gpu.buf(linhas * l.saida)?;
            self.gpu.r_gemm_f32(y.p, l.w.p, x.p, l.entrada, l.saida, linhas)?;
            match &l.b {
                Some(b) => self.mais(y, b, linhas, l.saida, 0),
                None => Ok(y),
            }
        }

        fn norma(&self, x: &Buf, linhas: usize, n: usize, w: &Buf, b: &Buf, eps: f32) -> Result<Buf> {
            let y = self.gpu.buf(linhas * n)?;
            let nn = n as i32;
            self.gpu.lancar(self.m.f[0], (linhas as u32, 1), 256, &mut args![y.p, x.p, w.p, b.p, nn, eps])?;
            Ok(y)
        }

        fn atencao(&self, q: &Buf, k: &Buf, v: &Buf, nq: usize, nk: usize, cab: usize, d: usize) -> Result<Buf> {
            let o = self.gpu.buf(nq * cab * d)?;
            self.gpu.r_atencao_cruzada(o.p, q.p, k.p, v.p, (nq, nk), cab, d, 1.0 / (d as f32).sqrt())?;
            Ok(o)
        }

        fn gelu(&self, x: Buf, n: usize) -> Result<Buf> {
            self.ativar(x, n, 0)
        }

        fn silu(&self, x: Buf, n: usize) -> Result<Buf> {
            self.ativar(x, n, 1)
        }

        fn geglu(&self, x: &Buf, linhas: usize, n: usize) -> Result<Buf> {
            let y = self.gpu.buf(linhas * n)?;
            let (l, nn) = (linhas as i32, n as i32);
            self.gpu.lancar(self.m.f[2], ((linhas * n).div_ceil(256) as u32, 1), 256, &mut args![y.p, x.p, l, nn])?;
            Ok(y)
        }

        fn somar(&self, a: Buf, b: &Buf, linhas: usize, n: usize) -> Result<Buf> {
            self.mais(a, b, linhas, n, n)
        }

        fn amostrar(&self, planos: &Buf, pontos: &[[f32; 3]], lado: usize, c: usize, larg: usize) -> Result<Buf> {
            let p = self.gpu.buf_de(pontos)?;
            let y = self.gpu.buf(pontos.len() * larg)?;
            let (n, l, cc, w) = (pontos.len() as i32, lado as i32, c as i32, larg as i32);
            self.gpu.lancar(self.m.f[4], ((pontos.len() * larg).div_ceil(256) as u32, 1), 256, &mut args![y.p, planos.p, p.p, n, l, cc, w])?;
            Ok(y)
        }
    }
}
