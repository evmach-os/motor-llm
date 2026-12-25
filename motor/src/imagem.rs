//! Pré-processamento de imagem igual ao oficial do Gemma 4 (`image_processing_pil_gemma4.py`):
//!
//! 1. tamanho-alvo: o maior que cabe em `max_patches` patches de 16 px, preservando o aspecto, com os lados
//!    múltiplos de `pooling · patch` (48 px);
//! 2. redimensionamento BICÚBICO do Pillow (com antialias), reproduzido bit a bit: coeficientes em ponto fixo
//!    de 22 bits, primeiro na horizontal e depois na vertical (`libImaging/Resample.c`);
//! 3. ÷255 (sem normalização) e recorte em patches de 16 × 16 na ordem (linha, coluna, canal), com a posição
//!    (x, y) de cada patch.

use anyhow::{Result, bail};

/// Uma imagem pronta para a torre de visão: só os patches reais (sem preenchimento).
pub struct Patches {
    /// `[n, patch · patch · 3]`, valores em [0, 1]
    pub valores: Vec<f32>,
    /// (x, y) de cada patch, em patches
    pub posicoes: Vec<(i32, i32)>,
    /// patches por linha e por coluna
    pub largura: usize,
    pub altura: usize,
}

/// `get_aspect_ratio_preserving_size` oficial → (altura, largura) em pixels.
pub fn tamanho_alvo(altura: usize, largura: usize, patch: usize, max_patches: usize, pooling: usize) -> Result<(usize, usize)> {
    let total = (altura * largura) as f64;
    let alvo = (max_patches * patch * patch) as f64;
    let fator = (alvo / total).sqrt();
    let (ideal_h, ideal_w) = (fator * altura as f64, fator * largura as f64);
    let lado = pooling * patch;
    let mut th = (ideal_h / lado as f64).floor() as usize * lado;
    let mut tw = (ideal_w / lado as f64).floor() as usize * lado;
    if th == 0 && tw == 0 {
        bail!("imagem pequena demais para o orçamento de tokens");
    }
    let max_lado = (max_patches / (pooling * pooling)) * lado;
    if th == 0 {
        th = lado;
        tw = ((largura as f64 / altura as f64).floor() as usize * lado).min(max_lado);
    } else if tw == 0 {
        tw = lado;
        th = ((altura as f64 / largura as f64).floor() as usize * lado).min(max_lado);
    }
    if th * tw > alvo as usize {
        bail!("{altura}×{largura} → {th}×{tw} passa de {max_patches} patches");
    }
    Ok((th, tw))
}

fn bicubico(x: f64) -> f64 {
    const A: f64 = -0.5;
    let x = x.abs();
    if x < 1.0 {
        ((A + 2.0) * x - (A + 3.0)) * x * x + 1.0
    } else if x < 2.0 {
        (((x - 5.0) * x + 8.0) * x - 4.0) * A
    } else {
        0.0
    }
}

const BITS: u32 = 32 - 8 - 2;

/// Coeficientes de uma dimensão: para cada saída, (início, quantidade) e os pesos em ponto fixo.
fn coeficientes(entrada: usize, saida: usize) -> (Vec<(usize, usize)>, Vec<i32>, usize) {
    let escala = entrada as f64 / saida as f64;
    let filtro_escala = escala.max(1.0);
    let suporte = 2.0 * filtro_escala;
    let ksize = suporte.ceil() as usize * 2 + 1;
    let mut limites = Vec::with_capacity(saida);
    let mut kk = vec![0i32; saida * ksize];
    for xx in 0..saida {
        let centro = (xx as f64 + 0.5) * escala;
        let ss = 1.0 / filtro_escala;
        let xmin = ((centro - suporte + 0.5) as isize).max(0) as usize;
        let xmax = ((centro + suporte + 0.5) as isize).min(entrada as isize) as usize - xmin;
        let mut w = vec![0.0f64; xmax];
        let mut soma = 0.0;
        for (x, wx) in w.iter_mut().enumerate() {
            *wx = bicubico((x as f64 + xmin as f64 - centro + 0.5) * ss);
            soma += *wx;
        }
        for (x, wx) in w.iter().enumerate() {
            let k = if soma != 0.0 { wx / soma } else { *wx };
            // arredondamento do Pillow (`normalize_coeffs_8bpc`)
            kk[xx * ksize + x] = if k < 0.0 { (-0.5 + k * f64::from(1u32 << BITS)) as i32 } else { (0.5 + k * f64::from(1u32 << BITS)) as i32 };
        }
        limites.push((xmin, xmax));
    }
    (limites, kk, ksize)
}

fn clip8(v: i64) -> u8 {
    (v >> BITS).clamp(0, 255) as u8
}

/// Redimensiona RGB8 (`largura × altura × 3`) com o bicúbico do Pillow.
pub fn redimensionar(rgb: &[u8], largura: usize, altura: usize, nova_largura: usize, nova_altura: usize) -> Vec<u8> {
    // horizontal
    let meio: Vec<u8> = if nova_largura != largura {
        let (lim, kk, ks) = coeficientes(largura, nova_largura);
        let mut m = vec![0u8; altura * nova_largura * 3];
        for y in 0..altura {
            for (xx, &(xmin, n)) in lim.iter().enumerate() {
                let k = &kk[xx * ks..xx * ks + n];
                for c in 0..3 {
                    let mut ss: i64 = 1 << (BITS - 1);
                    for (x, &kx) in k.iter().enumerate() {
                        ss += i64::from(rgb[(y * largura + xmin + x) * 3 + c]) * i64::from(kx);
                    }
                    m[(y * nova_largura + xx) * 3 + c] = clip8(ss);
                }
            }
        }
        m
    } else {
        rgb.to_vec()
    };
    if nova_altura == altura {
        return meio;
    }
    // vertical
    let (lim, kk, ks) = coeficientes(altura, nova_altura);
    let mut s = vec![0u8; nova_altura * nova_largura * 3];
    for (yy, &(ymin, n)) in lim.iter().enumerate() {
        let k = &kk[yy * ks..yy * ks + n];
        for x in 0..nova_largura {
            for c in 0..3 {
                let mut ss: i64 = 1 << (BITS - 1);
                for (y, &ky) in k.iter().enumerate() {
                    ss += i64::from(meio[((ymin + y) * nova_largura + x) * 3 + c]) * i64::from(ky);
                }
                s[(yy * nova_largura + x) * 3 + c] = clip8(ss);
            }
        }
    }
    s
}

/// RGB8 → patches prontos (com o redimensionamento oficial para `max_patches`).
pub fn preparar(rgb: &[u8], largura: usize, altura: usize, patch: usize, max_patches: usize, pooling: usize) -> Result<Patches> {
    if rgb.len() != largura * altura * 3 {
        bail!("imagem com {} bytes para {largura}×{altura} RGB", rgb.len());
    }
    let (th, tw) = tamanho_alvo(altura, largura, patch, max_patches, pooling)?;
    let img = if (th, tw) == (altura, largura) { rgb.to_vec() } else { redimensionar(rgb, largura, altura, tw, th) };
    let (ph, pw) = (th / patch, tw / patch);
    let por = patch * patch * 3;
    let mut valores = vec![0.0f32; ph * pw * por];
    let mut posicoes = Vec::with_capacity(ph * pw);
    for py in 0..ph {
        for px in 0..pw {
            let base = (py * pw + px) * por;
            for yy in 0..patch {
                for xx in 0..patch {
                    for c in 0..3 {
                        let v = img[((py * patch + yy) * tw + px * patch + xx) * 3 + c];
                        // ÷255 como o oficial (em f64, depois f32)
                        valores[base + (yy * patch + xx) * 3 + c] = (f64::from(v) * (1.0 / 255.0)) as f32;
                    }
                }
            }
            posicoes.push((px as i32, py as i32));
        }
    }
    Ok(Patches { valores, posicoes, largura: pw, altura: ph })
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn tamanho_alvo_como_o_oficial() {
        // 640 × 400 com 280 soft tokens (2520 patches): 48 px por lado múltiplo
        let (h, w) = tamanho_alvo(400, 640, 16, 2520, 3).unwrap();
        assert_eq!((h % 48, w % 48), (0, 0));
        assert!(h * w <= 2520 * 256);
        assert_eq!((h, w), (624, 1008));
    }

    #[test]
    fn redimensionar_mantem_cor_lisa() {
        let rgb: Vec<u8> = (0..100 * 60).flat_map(|_| [10u8, 200, 77]).collect();
        let r = redimensionar(&rgb, 100, 60, 48, 30);
        assert!(r.chunks(3).all(|p| p == [10, 200, 77]));
    }
}
