//! Precisão e medição das contas pesadas.
//!
//! - `Simulado`: faz as lineares como se rodassem em outro formato (bf16, fp16, int8), para medir quanto o
//!   resultado se afasta do f32 — camada a camada — ANTES de converter um modelo de verdade.
//! - `Medidor`: embrulha qualquer `Calculo` e conta tempo, chamadas e FLOPs das lineares.

use crate::comum::{Calculo, Cpu, Formato, Linear, srq};
use crate::ops;
use half::{bf16, f16};
use rayon::prelude::*;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Modo {
    /// ativações e pesos arredondados para bf16 (8 bits de expoente, 7 de mantissa)
    Bf16,
    /// ativações e pesos arredondados para fp16 (5 de expoente, 10 de mantissa — satura em 65504)
    Fp16,
    /// pesos quantizados por linha em int8 simétrico (escala = max|w|/127), ativações em f32
    Int8,
    /// pesos em blocos de 32 int8 com uma escala f16 por bloco (o formato Q8_0), ativações em f32 —
    /// vale para qualquer peso (f32 ou bf16)
    Q8,
}

impl Modo {
    pub fn de(nome: &str) -> Option<Self> {
        match nome {
            "bf16" => Some(Self::Bf16),
            "fp16" => Some(Self::Fp16),
            "int8" => Some(Self::Int8),
            "q8" => Some(Self::Q8),
            _ => None,
        }
    }
}

fn arredondar(v: f32, m: Modo) -> f32 {
    match m {
        Modo::Bf16 => bf16::from_f32(v).to_f32(),
        Modo::Fp16 => f16::from_f32(v).to_f32(),
        Modo::Int8 | Modo::Q8 => v,
    }
}

/// Q8_0 no lugar: cada bloco de 32 vira int8 × escala (max|w|/127, guardada em f16).
pub fn quantizar_q8(v: &mut [f32]) {
    for bloco in v.chunks_mut(32) {
        let max = bloco.iter().fold(0.0f32, |a, x| a.max(x.abs()));
        let esc = f16::from_f32(max / 127.0).to_f32();
        if esc == 0.0 {
            bloco.iter_mut().for_each(|x| *x = 0.0);
            continue;
        }
        bloco.iter_mut().for_each(|x| *x = (*x / esc).round().clamp(-127.0, 127.0) * esc);
    }
}

/// Lineares simuladas no `Modo`. As operações fora das lineares (normas, softmax…) continuam em f32 —
/// é o que um motor real costuma fazer: só as matrizes vão para o formato reduzido.
pub struct Simulado(pub Modo);

impl Calculo for Simulado {
    fn linear(&self, x: &[f32], t: usize, l: &Linear) -> Vec<f32> {
        let m = self.0;
        let mut xs: Vec<f32> = x.iter().map(|&v| arredondar(v, m)).collect();
        srq(&mut xs, l.srq_entrada);
        let mut y = vec![0.0f32; t * l.saida];
        let colunas: Vec<Vec<f32>> = (0..l.saida)
            .into_par_iter()
            .map_init(
                || vec![0.0f32; l.entrada],
                |buf, o| {
                    l.linha(o, buf);
                    match m {
                        Modo::Int8 => {
                            if matches!(l.formato, Formato::F32(_)) {
                                let max = buf.iter().fold(0.0f32, |a, v| a.max(v.abs()));
                                let esc = if max > 0.0 { max / 127.0 } else { 1.0 };
                                buf.iter_mut().for_each(|v| *v = (*v / esc).round().clamp(-127.0, 127.0) * esc);
                            }
                        }
                        Modo::Q8 => {
                            if !matches!(l.formato, Formato::Int { .. }) {
                                quantizar_q8(buf);
                            }
                        }
                        _ => buf.iter_mut().for_each(|v| *v = arredondar(*v, m)),
                    }
                    (0..t).map(|ti| arredondar(ops::dot(buf, &xs[ti * l.entrada..(ti + 1) * l.entrada]), m)).collect()
                },
            )
            .collect();
        for (o, col) in colunas.iter().enumerate() {
            for ti in 0..t {
                y[ti * l.saida + o] = col[ti];
            }
        }
        srq(&mut y, l.srq_saida);
        y
    }
}

/// Embrulha um `Calculo` e mede: tempo nas lineares, número de chamadas e FLOPs (2·t·entrada·saída).
pub struct Medidor<'a> {
    pub dentro: &'a dyn Calculo,
    ns: AtomicU64,
    flops: AtomicU64,
    chamadas: AtomicU64,
}

impl<'a> Medidor<'a> {
    pub fn novo(dentro: &'a dyn Calculo) -> Self {
        Self { dentro, ns: AtomicU64::new(0), flops: AtomicU64::new(0), chamadas: AtomicU64::new(0) }
    }
    /// (segundos nas lineares, FLOPs, chamadas) desde o último `zerar`
    pub fn leitura(&self) -> (f64, u64, u64) {
        (self.ns.load(Ordering::Relaxed) as f64 / 1e9, self.flops.load(Ordering::Relaxed), self.chamadas.load(Ordering::Relaxed))
    }
    pub fn zerar(&self) {
        self.ns.store(0, Ordering::Relaxed);
        self.flops.store(0, Ordering::Relaxed);
        self.chamadas.store(0, Ordering::Relaxed);
    }
}

impl Calculo for Medidor<'_> {
    fn gpu(&self) -> Option<&crate::gpu::Gpu> {
        self.dentro.gpu()
    }

    fn anotar(&self, flops: u64, chamadas: u64) {
        self.flops.fetch_add(flops, Ordering::Relaxed);
        self.chamadas.fetch_add(chamadas, Ordering::Relaxed);
    }

    fn linear(&self, x: &[f32], t: usize, l: &Linear) -> Vec<f32> {
        let ini = Instant::now();
        let y = self.dentro.linear(x, t, l);
        self.ns.fetch_add(ini.elapsed().as_nanos() as u64, Ordering::Relaxed);
        self.flops.fetch_add(2 * (t * l.entrada * l.saida) as u64, Ordering::Relaxed);
        self.chamadas.fetch_add(1, Ordering::Relaxed);
        y
    }

    fn lineares(&self, x: &[f32], t: usize, ls: &[&Linear]) -> Vec<Vec<f32>> {
        let ini = Instant::now();
        let y = self.dentro.lineares(x, t, ls);
        self.ns.fetch_add(ini.elapsed().as_nanos() as u64, Ordering::Relaxed);
        let f: usize = ls.iter().map(|l| 2 * t * l.entrada * l.saida).sum();
        self.flops.fetch_add(f as u64, Ordering::Relaxed);
        self.chamadas.fetch_add(1, Ordering::Relaxed);
        y
    }

    fn matriz(&self, x: &[f32], t: usize, w: &[f32], entrada: usize, saida: usize) -> Vec<f32> {
        let ini = Instant::now();
        let y = self.dentro.matriz(x, t, w, entrada, saida);
        self.ns.fetch_add(ini.elapsed().as_nanos() as u64, Ordering::Relaxed);
        self.flops.fetch_add(2 * (t * entrada * saida) as u64, Ordering::Relaxed);
        self.chamadas.fetch_add(1, Ordering::Relaxed);
        y
    }
}

/// O `Cpu` de referência, para quem precisa de um `&'static dyn Calculo`.
pub static CPU: Cpu = Cpu;
