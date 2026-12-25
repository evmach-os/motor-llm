//! Operações de referência em CPU (f32). São a "verdade" contra a qual cada kernel de GPU é conferido.
//! Matrizes em ordem de linha: `x` com `t` linhas de `n` colunas = `x[t*n..(t+1)*n]` é a linha t.

use rayon::prelude::*;

/// A CPU tem AVX2 + FMA? (decidido uma vez; sem isso, o caminho escalar)
#[cfg(target_arch = "x86_64")]
fn avx2() -> bool {
    static TEM: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *TEM.get_or_init(|| std::arch::is_x86_feature_detected!("avx2") && std::arch::is_x86_feature_detected!("fma"))
}

/// Produto escalar. Com AVX2 + FMA (qualquer CPU desde 2013), 32 valores por volta; sem, 8 acumuladores
/// que o compilador vetoriza sem `unsafe`.
#[inline]
pub fn dot(a: &[f32], b: &[f32]) -> f32 {
    #[cfg(target_arch = "x86_64")]
    if avx2() {
        // SAFETY: AVX2 e FMA conferidos acima.
        return unsafe { simd::dot_f32(a, b) };
    }
    dot_escalar(a, b)
}

/// Produto escalar de uma linha de pesos em bf16 (os bits, como no arquivo) com `x` em f32, sem converter a
/// linha para um buffer antes: lê metade dos bytes. bf16 → f32 é exato (os 16 bits altos do f32).
#[inline]
pub fn dot_bf16(w: &[u16], x: &[f32]) -> f32 {
    #[cfg(target_arch = "x86_64")]
    if avx2() {
        // SAFETY: AVX2 e FMA conferidos acima.
        return unsafe { simd::dot_bf16(w, x) };
    }
    w.iter().zip(x).map(|(&a, b)| f32::from_bits(u32::from(a) << 16) * b).sum()
}

/// Produto escalar de uma linha Q8 (int8 + uma escala f16 por bloco de 32) com `x` em f32.
#[inline]
pub fn dot_q8(w: &[i8], escalas: &[u16], x: &[f32]) -> f32 {
    #[cfg(target_arch = "x86_64")]
    if avx2() {
        // SAFETY: AVX2 e FMA conferidos acima.
        return unsafe { simd::dot_q8(w, escalas, x) };
    }
    w.chunks(32).zip(escalas).zip(x.chunks(32)).map(|((wb, &e), xb)| crate::comum::f16_para_f32(e) * wb.iter().zip(xb).map(|(&a, b)| f32::from(a) * b).sum::<f32>()).sum()
}

/// Produto escalar de uma linha Q6 (blocos de 24 bytes + uma escala f16, ver `formatos`) com `x` em f32.
#[inline]
pub fn dot_q6(w: &[u8], escalas: &[u16], x: &[f32]) -> f32 {
    #[cfg(target_arch = "x86_64")]
    if avx2() {
        // SAFETY: AVX2 e FMA conferidos acima.
        return unsafe { simd::dot_q6(w, escalas, x) };
    }
    dot_q6_escalar(w, escalas, x)
}

fn dot_q6_escalar(w: &[u8], escalas: &[u16], x: &[f32]) -> f32 {
    w.chunks(24)
        .zip(escalas)
        .zip(x.chunks(32))
        .map(|((wb, &e), xb)| crate::comum::f16_para_f32(e) * crate::formatos::desempacotar_q6(wb).iter().zip(xb).map(|(&a, b)| f32::from(a) * b).sum::<f32>())
        .sum()
}

/// `s += a · w`, com `w` em bf16 (a soma ponderada dos valores na atenção com cache em bf16).
#[inline]
pub fn somar_bf16(s: &mut [f32], a: f32, w: &[u16]) {
    #[cfg(target_arch = "x86_64")]
    if avx2() {
        // SAFETY: AVX2 e FMA conferidos acima.
        return unsafe { simd::somar_bf16(s, a, w) };
    }
    s.iter_mut().zip(w).for_each(|(o, &b)| *o += a * f32::from_bits(u32::from(b) << 16));
}

/// `s += a · w`, com `w` em Q8.
#[inline]
pub fn somar_q8(s: &mut [f32], a: f32, w: &[i8], escalas: &[u16]) {
    #[cfg(target_arch = "x86_64")]
    if avx2() {
        // SAFETY: AVX2 e FMA conferidos acima.
        return unsafe { simd::somar_q8(s, a, w, escalas) };
    }
    somar_q8_escalar(s, a, w, escalas);
}

fn somar_q8_escalar(s: &mut [f32], a: f32, w: &[i8], escalas: &[u16]) {
    for ((sb, wb), &e) in s.chunks_mut(32).zip(w.chunks(32)).zip(escalas) {
        let ae = a * crate::comum::f16_para_f32(e);
        sb.iter_mut().zip(wb).for_each(|(o, &q)| *o += ae * f32::from(q));
    }
}

/// `s += a · w`, com `w` em Q6.
#[inline]
pub fn somar_q6(s: &mut [f32], a: f32, w: &[u8], escalas: &[u16]) {
    #[cfg(target_arch = "x86_64")]
    if avx2() {
        // SAFETY: AVX2 e FMA conferidos acima.
        return unsafe { simd::somar_q6(s, a, w, escalas) };
    }
    somar_q6_escalar(s, a, w, escalas);
}

fn somar_q6_escalar(s: &mut [f32], a: f32, w: &[u8], escalas: &[u16]) {
    for ((sb, wb), &e) in s.chunks_mut(32).zip(w.chunks(24)).zip(escalas) {
        let ae = a * crate::comum::f16_para_f32(e);
        sb.iter_mut().zip(crate::formatos::desempacotar_q6(wb)).for_each(|(o, q)| *o += ae * f32::from(q));
    }
}

fn dot_escalar(a: &[f32], b: &[f32]) -> f32 {
    let mut acc = [0.0f32; 8];
    let ((ca, ra), (cb, rb)) = (a.as_chunks::<8>(), b.as_chunks::<8>());
    for (x, y) in ca.iter().zip(cb) {
        for i in 0..8 {
            acc[i] += x[i] * y[i];
        }
    }
    let mut s: f32 = acc.iter().sum();
    for (x, y) in ra.iter().zip(rb) {
        s += x * y;
    }
    s
}

#[cfg(target_arch = "x86_64")]
mod simd {
    use std::arch::x86_64::*;

    #[inline]
    #[target_feature(enable = "avx2,fma")]
    unsafe fn somar(v: __m256) -> f32 {
        let a = _mm256_extractf128_ps(v, 1);
        let b = _mm256_castps256_ps128(v);
        let s = _mm_add_ps(a, b);
        let s = _mm_add_ps(s, _mm_movehl_ps(s, s));
        let s = _mm_add_ss(s, _mm_shuffle_ps(s, s, 1));
        _mm_cvtss_f32(s)
    }

    #[target_feature(enable = "avx2,fma")]
    pub unsafe fn dot_f32(a: &[f32], b: &[f32]) -> f32 {
        let n = a.len().min(b.len());
        let (pa, pb) = (a.as_ptr(), b.as_ptr());
        let (mut s0, mut s1, mut s2, mut s3) = (_mm256_setzero_ps(), _mm256_setzero_ps(), _mm256_setzero_ps(), _mm256_setzero_ps());
        let mut i = 0;
        // SAFETY: i + 32 ≤ n nas leituras.
        unsafe {
            while i + 32 <= n {
                s0 = _mm256_fmadd_ps(_mm256_loadu_ps(pa.add(i)), _mm256_loadu_ps(pb.add(i)), s0);
                s1 = _mm256_fmadd_ps(_mm256_loadu_ps(pa.add(i + 8)), _mm256_loadu_ps(pb.add(i + 8)), s1);
                s2 = _mm256_fmadd_ps(_mm256_loadu_ps(pa.add(i + 16)), _mm256_loadu_ps(pb.add(i + 16)), s2);
                s3 = _mm256_fmadd_ps(_mm256_loadu_ps(pa.add(i + 24)), _mm256_loadu_ps(pb.add(i + 24)), s3);
                i += 32;
            }
            while i + 8 <= n {
                s0 = _mm256_fmadd_ps(_mm256_loadu_ps(pa.add(i)), _mm256_loadu_ps(pb.add(i)), s0);
                i += 8;
            }
            let mut s = somar(_mm256_add_ps(_mm256_add_ps(s0, s1), _mm256_add_ps(s2, s3)));
            while i < n {
                s += *pa.add(i) * *pb.add(i);
                i += 1;
            }
            s
        }
    }

    /// 8 int8 → 8 f32.
    #[inline]
    #[target_feature(enable = "avx2,fma")]
    unsafe fn i8x8(p: *const i8) -> __m256 {
        // SAFETY: o chamador garante 8 bytes legíveis em `p`.
        unsafe { _mm256_cvtepi32_ps(_mm256_cvtepi8_epi32(_mm_loadl_epi64(p as *const __m128i))) }
    }

    #[target_feature(enable = "avx2,fma")]
    pub unsafe fn dot_q8(w: &[i8], escalas: &[u16], x: &[f32]) -> f32 {
        let blocos = (w.len().min(x.len()) / 32).min(escalas.len());
        let (pw, px) = (w.as_ptr(), x.as_ptr());
        let (mut s0, mut s1) = (_mm256_setzero_ps(), _mm256_setzero_ps());
        // SAFETY: cada bloco lê 32 valores de `w` e de `x`, dentro de `blocos · 32`.
        unsafe {
            for b in 0..blocos {
                let e = _mm256_set1_ps(crate::comum::f16_para_f32(*escalas.get_unchecked(b)));
                let i = b * 32;
                let mut t = _mm256_mul_ps(i8x8(pw.add(i)), _mm256_loadu_ps(px.add(i)));
                t = _mm256_fmadd_ps(i8x8(pw.add(i + 8)), _mm256_loadu_ps(px.add(i + 8)), t);
                let mut u = _mm256_mul_ps(i8x8(pw.add(i + 16)), _mm256_loadu_ps(px.add(i + 16)));
                u = _mm256_fmadd_ps(i8x8(pw.add(i + 24)), _mm256_loadu_ps(px.add(i + 24)), u);
                s0 = _mm256_fmadd_ps(t, e, s0);
                s1 = _mm256_fmadd_ps(u, e, s1);
            }
            somar(_mm256_add_ps(s0, s1))
        }
    }

    /// Um bloco Q6 (24 bytes) → 32 f32, em quatro vetores. `_mm256_shuffle_epi8` não cruza as metades de 128 bits, então
    /// cada metade recebe os seus 12 bytes; a segunda leitura começa no byte 8 para não passar do fim do bloco.
    #[inline]
    #[target_feature(enable = "avx2,fma")]
    unsafe fn q6x32(p: *const u8) -> [__m256; 4] {
        // SAFETY: o chamador garante 24 bytes legíveis em `p` (as leituras são 0..16 e 8..24).
        let v = unsafe { _mm256_set_m128i(_mm_loadu_si128(p.add(8) as *const __m128i), _mm_loadu_si128(p as *const __m128i)) };
        // 3 bytes (4 valores) em cada palavra de 32 bits
        #[rustfmt::skip]
        let grupos = _mm256_setr_epi8(
            0, 1, 2, -1, 3, 4, 5, -1, 6, 7, 8, -1, 9, 10, 11, -1,
            4, 5, 6, -1, 7, 8, 9, -1, 10, 11, 12, -1, 13, 14, 15, -1,
        );
        let w = _mm256_shuffle_epi8(v, grupos);
        // cada campo de 6 bits no seu byte
        let a = _mm256_and_si256(w, _mm256_set1_epi32(0x3F));
        let b = _mm256_and_si256(_mm256_slli_epi32::<2>(w), _mm256_set1_epi32(0x3F00));
        let c = _mm256_and_si256(_mm256_slli_epi32::<4>(w), _mm256_set1_epi32(0x3F_0000));
        let d = _mm256_and_si256(_mm256_slli_epi32::<6>(w), _mm256_set1_epi32(0x3F00_0000));
        let u = _mm256_or_si256(_mm256_or_si256(a, b), _mm256_or_si256(c, d));
        // sinal de 6 bits → 8 bits
        let s = _mm256_set1_epi8(0x20);
        let q = _mm256_sub_epi8(_mm256_xor_si256(u, s), s);
        let (lo, hi) = (_mm256_castsi256_si128(q), _mm256_extracti128_si256::<1>(q));
        [
            _mm256_cvtepi32_ps(_mm256_cvtepi8_epi32(lo)),
            _mm256_cvtepi32_ps(_mm256_cvtepi8_epi32(_mm_srli_si128::<8>(lo))),
            _mm256_cvtepi32_ps(_mm256_cvtepi8_epi32(hi)),
            _mm256_cvtepi32_ps(_mm256_cvtepi8_epi32(_mm_srli_si128::<8>(hi))),
        ]
    }

    #[target_feature(enable = "avx2,fma")]
    pub unsafe fn dot_q6(w: &[u8], escalas: &[u16], x: &[f32]) -> f32 {
        let blocos = (w.len() / 24).min(x.len() / 32).min(escalas.len());
        let (pw, px) = (w.as_ptr(), x.as_ptr());
        let (mut s0, mut s1) = (_mm256_setzero_ps(), _mm256_setzero_ps());
        // SAFETY: cada bloco lê 24 bytes de `w` e 32 valores de `x`, dentro de `blocos`.
        unsafe {
            for b in 0..blocos {
                let e = _mm256_set1_ps(crate::comum::f16_para_f32(*escalas.get_unchecked(b)));
                let q = q6x32(pw.add(b * 24));
                let i = b * 32;
                let mut t = _mm256_mul_ps(q[0], _mm256_loadu_ps(px.add(i)));
                t = _mm256_fmadd_ps(q[1], _mm256_loadu_ps(px.add(i + 8)), t);
                let mut u = _mm256_mul_ps(q[2], _mm256_loadu_ps(px.add(i + 16)));
                u = _mm256_fmadd_ps(q[3], _mm256_loadu_ps(px.add(i + 24)), u);
                s0 = _mm256_fmadd_ps(t, e, s0);
                s1 = _mm256_fmadd_ps(u, e, s1);
            }
            somar(_mm256_add_ps(s0, s1))
        }
    }

    #[target_feature(enable = "avx2,fma")]
    pub unsafe fn somar_bf16(s: &mut [f32], a: f32, w: &[u16]) {
        let n = s.len().min(w.len());
        let (ps, pw, va) = (s.as_mut_ptr(), w.as_ptr(), _mm256_set1_ps(a));
        let mut i = 0;
        // SAFETY: i + 8 ≤ n nas voltas vetoriais, i < n no resto.
        unsafe {
            while i + 8 <= n {
                _mm256_storeu_ps(ps.add(i), _mm256_fmadd_ps(va, bf16x8(pw.add(i)), _mm256_loadu_ps(ps.add(i))));
                i += 8;
            }
            while i < n {
                *ps.add(i) += a * f32::from_bits(u32::from(*pw.add(i)) << 16);
                i += 1;
            }
        }
    }

    #[target_feature(enable = "avx2,fma")]
    pub unsafe fn somar_q8(s: &mut [f32], a: f32, w: &[i8], escalas: &[u16]) {
        let blocos = (w.len().min(s.len()) / 32).min(escalas.len());
        let (ps, pw) = (s.as_mut_ptr(), w.as_ptr());
        // SAFETY: cada bloco toca 32 valores de `w` e de `s`, dentro de `blocos · 32`.
        unsafe {
            for b in 0..blocos {
                let ae = _mm256_set1_ps(a * crate::comum::f16_para_f32(*escalas.get_unchecked(b)));
                for i in (b * 32..(b + 1) * 32).step_by(8) {
                    _mm256_storeu_ps(ps.add(i), _mm256_fmadd_ps(ae, i8x8(pw.add(i)), _mm256_loadu_ps(ps.add(i))));
                }
            }
        }
    }

    #[target_feature(enable = "avx2,fma")]
    pub unsafe fn somar_q6(s: &mut [f32], a: f32, w: &[u8], escalas: &[u16]) {
        let blocos = (w.len() / 24).min(s.len() / 32).min(escalas.len());
        let (ps, pw) = (s.as_mut_ptr(), w.as_ptr());
        // SAFETY: cada bloco lê 24 bytes de `w` e toca 32 valores de `s`, dentro de `blocos`.
        unsafe {
            for b in 0..blocos {
                let ae = _mm256_set1_ps(a * crate::comum::f16_para_f32(*escalas.get_unchecked(b)));
                for (j, q) in q6x32(pw.add(b * 24)).into_iter().enumerate() {
                    let p = ps.add(b * 32 + j * 8);
                    _mm256_storeu_ps(p, _mm256_fmadd_ps(ae, q, _mm256_loadu_ps(p)));
                }
            }
        }
    }

    /// 8 valores bf16 → f32: estende para 32 bits e desloca para a metade alta.
    #[inline]
    #[target_feature(enable = "avx2,fma")]
    unsafe fn bf16x8(p: *const u16) -> __m256 {
        // SAFETY: o chamador garante 8 u16 legíveis em `p`.
        unsafe { _mm256_castsi256_ps(_mm256_slli_epi32(_mm256_cvtepu16_epi32(_mm_loadu_si128(p as *const __m128i)), 16)) }
    }

    #[target_feature(enable = "avx2,fma")]
    pub unsafe fn dot_bf16(w: &[u16], x: &[f32]) -> f32 {
        let n = w.len().min(x.len());
        let (pw, px) = (w.as_ptr(), x.as_ptr());
        let (mut s0, mut s1, mut s2, mut s3) = (_mm256_setzero_ps(), _mm256_setzero_ps(), _mm256_setzero_ps(), _mm256_setzero_ps());
        let mut i = 0;
        // SAFETY: i + 32 ≤ n nas leituras.
        unsafe {
            while i + 32 <= n {
                s0 = _mm256_fmadd_ps(bf16x8(pw.add(i)), _mm256_loadu_ps(px.add(i)), s0);
                s1 = _mm256_fmadd_ps(bf16x8(pw.add(i + 8)), _mm256_loadu_ps(px.add(i + 8)), s1);
                s2 = _mm256_fmadd_ps(bf16x8(pw.add(i + 16)), _mm256_loadu_ps(px.add(i + 16)), s2);
                s3 = _mm256_fmadd_ps(bf16x8(pw.add(i + 24)), _mm256_loadu_ps(px.add(i + 24)), s3);
                i += 32;
            }
            while i + 8 <= n {
                s0 = _mm256_fmadd_ps(bf16x8(pw.add(i)), _mm256_loadu_ps(px.add(i)), s0);
                i += 8;
            }
            let mut s = somar(_mm256_add_ps(_mm256_add_ps(s0, s1), _mm256_add_ps(s2, s3)));
            while i < n {
                s += f32::from_bits(u32::from(*pw.add(i)) << 16) * *px.add(i);
                i += 1;
            }
            s
        }
    }
}


/// y = x · Wᵀ, com W no formato do PyTorch: `[saida, entrada]`. x: `[t, entrada]` → y: `[t, saida]`.
pub fn linear(x: &[f32], t: usize, w: &[f32], entrada: usize, saida: usize) -> Vec<f32> {
    debug_assert_eq!(x.len(), t * entrada);
    debug_assert_eq!(w.len(), saida * entrada);
    let mut y = vec![0.0f32; t * saida];
    for (ti, linha_y) in y.chunks_mut(saida).enumerate() {
        let xr = &x[ti * entrada..(ti + 1) * entrada];
        linha_y
            .par_iter_mut()
            .enumerate()
            .for_each(|(o, v)| *v = dot(&w[o * entrada..(o + 1) * entrada], xr));
    }
    y
}

/// RMSNorm por linha: x / sqrt(média(x²) + eps) · peso. Igual ao `Lfm3RMSNorm` (contas em f32).
pub fn rmsnorm(x: &[f32], peso: &[f32], eps: f32) -> Vec<f32> {
    let n = peso.len();
    let mut y = vec![0.0f32; x.len()];
    for (xr, yr) in x.chunks(n).zip(y.chunks_mut(n)) {
        let ms = xr.iter().map(|v| v * v).sum::<f32>() / n as f32;
        let inv = 1.0 / (ms + eps).sqrt();
        for ((yi, xi), pi) in yr.iter_mut().zip(xr).zip(peso) {
            *yi = pi * (xi * inv);
        }
    }
    y
}

#[inline]
pub fn silu(v: f32) -> f32 {
    v / (1.0 + (-v).exp())
}

#[inline]
pub fn sigmoid(v: f32) -> f32 {
    1.0 / (1.0 + (-v).exp())
}

/// RoPE "rotate_half" sobre UM vetor de cabeça (`dim`), na posição `pos`.
/// out[i] = x[i]·cos − x[i+d/2]·sin ;  out[i+d/2] = x[i+d/2]·cos + x[i]·sin   (i < d/2)
pub fn rope(x: &mut [f32], pos: usize, inv_freq: &[f32]) {
    let meio = x.len() / 2;
    for i in 0..meio {
        let ang = pos as f32 * inv_freq[i];
        let (s, c) = ang.sin_cos();
        let (a, b) = (x[i], x[i + meio]);
        x[i] = a * c - b * s;
        x[i + meio] = b * c + a * s;
    }
}

/// RoPE em todas as cabeças de `x` (`[t, cabecas·d]`), token `ti` na posição `pos0 + ti`.
pub fn rope_cabecas(x: &mut [f32], t: usize, cabecas: usize, d: usize, pos0: usize, inv_freq: &[f32]) {
    for ti in 0..t {
        for cab in x[ti * cabecas * d..(ti + 1) * cabecas * d].chunks_mut(d) {
            rope(cab, pos0 + ti, inv_freq);
        }
    }
}

/// Convolução depthwise causal de largura `k`. `seq` traz `k-1` linhas de histórico seguidas das `t`
/// linhas novas (`[k-1+t, canais]`); `peso` é `[canais, k]`. out[t,c] = Σ_j peso[c,j] · seq[t+j, c].
pub fn conv_causal(seq: &[f32], t: usize, canais: usize, peso: &[f32], k: usize) -> Vec<f32> {
    let mut y = vec![0.0f32; t * canais];
    y.par_chunks_mut(canais).enumerate().for_each(|(ti, linha)| {
        for (c, out) in linha.iter_mut().enumerate() {
            let mut s = 0.0f32;
            for j in 0..k {
                s += peso[c * k + j] * seq[(ti + j) * canais + c];
            }
            *out = s;
        }
    });
    y
}

/// GELU aproximada por tanh (`gelu_pytorch_tanh`).
#[inline]
pub fn gelu_tanh(v: f32) -> f32 {
    0.5 * v * (1.0 + ((2.0f32 / std::f32::consts::PI).sqrt() * (v + 0.044715 * v * v * v)).tanh())
}

/// softplus(v) = ln(1 + eᵛ), como o PyTorch (linear acima de 20).
#[inline]
pub fn softplus(v: f32) -> f32 {
    if v > 20.0 { v } else { v.exp().ln_1p() }
}

/// x / sqrt(Σx² + eps) — o `l2norm` do Qwen3.5.
pub fn l2norm(x: &mut [f32], eps: f32) {
    let inv = 1.0 / (x.iter().map(|v| v * v).sum::<f32>() + eps).sqrt();
    x.iter_mut().for_each(|v| *v *= inv);
}

pub fn somar_em(destino: &mut [f32], outro: &[f32]) {
    destino.iter_mut().zip(outro).for_each(|(d, o)| *d += o);
}

pub fn argmax(v: &[f32]) -> usize {
    v.iter().enumerate().fold((0, f32::NEG_INFINITY), |m, (i, &x)| if x > m.1 { (i, x) } else { m }).0
}

#[cfg(test)]
mod testes_simd {
    #[test]
    fn simd_igual_ao_escalar() {
        let n = 1543; // não múltiplo de 32 nem de 8
        let a: Vec<f32> = (0..n).map(|i| ((i * 37 % 101) as f32 - 50.0) / 7.0).collect();
        let b: Vec<f32> = (0..n).map(|i| ((i * 53 % 97) as f32 - 48.0) / 11.0).collect();
        let w: Vec<u16> = a.iter().map(|v| (v.to_bits() >> 16) as u16).collect();
        let ref_f32 = super::dot_escalar(&a, &b);
        assert!((super::dot(&a, &b) - ref_f32).abs() <= 1e-3 * ref_f32.abs().max(1.0));
        let ref_bf16: f32 = w.iter().zip(&b).map(|(&x, y)| f32::from_bits(u32::from(x) << 16) * y).sum();
        assert!((super::dot_bf16(&w, &b) - ref_bf16).abs() <= 1e-3 * ref_bf16.abs().max(1.0));
        let n32 = 1536;
        let (q, e) = crate::comum::quantizar_q8(1, n32, |_, c| a[c]);
        let ref_q8: f32 = q.iter().enumerate().map(|(i, &v)| f32::from(v) * crate::comum::f16_para_f32(e[i / 32]) * b[i]).sum();
        assert!((super::dot_q8(&q, &e, &b[..n32]) - ref_q8).abs() <= 1e-3 * ref_q8.abs().max(1.0));
        let (q6, e6) = crate::formatos::quantizar_q6(1, n32, |_, c| a[c]);
        let ref_q6 = super::dot_q6_escalar(&q6, &e6, &b[..n32]);
        assert!((super::dot_q6(&q6, &e6, &b[..n32]) - ref_q6).abs() <= 1e-3 * ref_q6.abs().max(1.0));

        // somas ponderadas: valor a valor, contra o caminho escalar
        let perto = |x: &[f32], y: &[f32]| x.iter().zip(y).all(|(p, q)| (p - q).abs() <= 1e-5 * q.abs().max(1.0));
        let (mut x, mut y) = (b.clone(), b.clone());
        super::somar_bf16(&mut x, 0.37, &w);
        y.iter_mut().zip(&w).for_each(|(o, &v)| *o += 0.37 * f32::from_bits(u32::from(v) << 16));
        assert!(perto(&x, &y), "somar_bf16");
        let (mut x, mut y) = (b[..n32].to_vec(), b[..n32].to_vec());
        super::somar_q8(&mut x, 0.37, &q, &e);
        super::somar_q8_escalar(&mut y, 0.37, &q, &e);
        assert!(perto(&x, &y), "somar_q8");
        super::somar_q6(&mut x, -1.5, &q6, &e6);
        super::somar_q6_escalar(&mut y, -1.5, &q6, &e6);
        assert!(perto(&x, &y), "somar_q6");
    }

    /// Cada valor de 6 bits em cada posição do bloco, pelo AVX2: um `x` de um só 1 lê uma posição por vez. O vetor tem
    /// exatamente 24 bytes.
    #[test]
    fn q6_vetorial_le_cada_posicao() {
        let um = half::f16::from_f32(1.0).to_bits();
        for desloc in 0..64i32 {
            let q: [i8; 32] = std::array::from_fn(|k| ((k as i32 * 5 + desloc) % 64 - 32) as i8);
            let mut b = vec![0u8; 24];
            crate::formatos::empacotar_q6(&q, &mut b);
            for (k, &v) in q.iter().enumerate() {
                let mut x = [0.0f32; 32];
                x[k] = 1.0;
                assert_eq!(super::dot_q6(&b, &[um], &x), f32::from(v), "posição {k}");
            }
        }
    }
}
