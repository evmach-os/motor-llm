//! Passar para a textura o que a malha perdeu: cada ponto da textura nova olha a versão alta, no mesmo lugar, e copia a cor, o
//! metal, a rugosidade e o relevo.

use crate::bvh::{Bvh, Toque};
use crate::cena::{Cena, Imagem, Material};
use crate::conta::*;
use crate::pintada::{Pintada, Ponto};
use rayon::prelude::*;

/// Amostras por lado em cada ponto da textura.
const AMOSTRAS: usize = 2;

/// Preenche `baixa` com um material e as imagens cor, metal-rugosidade, relevo e, se o original brilha, emissão.
/// `alcance`: até onde a versão alta pode estar da baixa.
pub fn assar(alta: &Pintada<'_>, arvore: &Bvh<'_>, baixa: &mut Cena, lado: usize, alcance: f32, parar: &(dyn Fn() -> bool + Sync)) -> Result<bool, String> {
    let n = lado * AMOSTRAS;
    // de quem é cada amostra
    let mut dono = vec![u32::MAX; n * n];
    for (t, f) in baixa.faces.iter().enumerate() {
        let p = f.map(|i| baixa.uv[i as usize].map(|x| x * n as f32));
        varrer(p, n, |x, y, _| dono[y * n + x] = t as u32);
    }
    let b: &Cena = baixa;
    let pontos: Vec<Option<(Ponto, V3)>> = (0..lado * lado)
        .into_par_iter()
        .map(|i| {
            if i % lado == 0 && parar() {
                return None;
            }
            let (x, y) = (i % lado * AMOSTRAS, i / lado * AMOSTRAS);
            let (mut s, mut relevo, mut q) = (Ponto::default(), [0f32; 3], 0f32);
            for k in 0..AMOSTRAS * AMOSTRAS {
                let (sx, sy) = (x + k % AMOSTRAS, y + k / AMOSTRAS);
                let t = dono[sy * n + sx];
                if t == u32::MAX {
                    continue;
                }
                let f = b.faces[t as usize].map(|i| i as usize);
                let w = pesos(f.map(|i| b.uv[i].map(|x| x * n as f32)), [sx as f32 + 0.5, sy as f32 + 0.5]);
                let normal = unitario(mistura(w, f.map(|i| b.nor[i])));
                let Some(toque) = achar(arvore, mistura(w, f.map(|i| b.pos[i])), normal, alcance) else { continue };
                let p = alta.ver(toque.face, toque.pesos, 1.0);
                let t4 = mistura(w, f.map(|i| b.tan[i]));
                let t = unitario([t4[0], t4[1], t4[2]]);
                let r = no_quadro(p.normal, t, vezes(cruz(normal, t), if t4[3] < 0.0 { -1.0 } else { 1.0 }), normal);
                s.cor = soma(s.cor, p.cor);
                s.emissao = soma(s.emissao, p.emissao);
                s.metal += p.metal;
                s.rugosidade += p.rugosidade;
                s.oclusao += p.oclusao;
                relevo = soma(relevo, r);
                q += 1.0;
            }
            (q > 0.0).then(|| {
                let k = 1.0 / q;
                (Ponto { cor: vezes(s.cor, k), emissao: vezes(s.emissao, k), metal: s.metal * k, rugosidade: s.rugosidade * k, oclusao: s.oclusao * k, normal: [0.0; 3] }, unitario(relevo))
            })
        })
        .collect();
    if parar() {
        return Err("cancelada".into());
    }
    let o = |x: f32| (x.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    let brilho = pontos.iter().flatten().flat_map(|p| p.0.emissao).fold(0f32, f32::max);
    let imagem = |vazio: [u8; 4], f: &(dyn Fn(&Ponto, V3) -> [u8; 4] + Sync)| {
        let px = pontos.par_iter().map(|p| p.as_ref().map(|p| f(&p.0, p.1))).collect();
        Imagem { largura: lado, altura: lado, px: espalhar(px, lado, vazio) }
    };
    let mut imagens = vec![
        imagem([128, 128, 128, 255], &|p, _| [o(srgb(p.cor[0])), o(srgb(p.cor[1])), o(srgb(p.cor[2])), 255]),
        imagem([255, 255, 0, 255], &|p, _| [o(p.oclusao), o(p.rugosidade), o(p.metal), 255]),
        imagem([128, 128, 255, 255], &|_, r| [o(r[0] * 0.5 + 0.5), o(r[1] * 0.5 + 0.5), o(r[2] * 0.5 + 0.5), 255]),
    ];
    if brilho > 0.0 {
        imagens.push(imagem([0, 0, 0, 255], &|p, _| [o(srgb(p.emissao[0])), o(srgb(p.emissao[1])), o(srgb(p.emissao[2])), 255]));
    }
    let oclusao = pontos.iter().flatten().any(|p| p.0.oclusao < 0.999);
    baixa.materiais = vec![Material {
        tex_cor: Some(0),
        tex_mr: Some(1),
        tex_relevo: Some(2),
        tex_oclusao: oclusao.then_some(1),
        tex_emissao: (brilho > 0.0).then_some(3),
        emissao: if brilho > 0.0 { [1.0; 3] } else { [0.0; 3] },
        ..Default::default()
    }];
    baixa.imagens = imagens;
    Ok(oclusao)
}

/// O lugar da versão alta que este ponto representa: o mais perto ao longo da normal, virado para o mesmo lado. Sem o lado, a
/// lâmina fina copiaria a cor das costas.
fn achar(arvore: &Bvh<'_>, p: V3, n: V3, alcance: f32) -> Option<Toque> {
    let virado = |f: u32| {
        let v = arvore.cantos(f);
        ponto(cruz(menos(v[1], v[0]), menos(v[2], v[0])), n) > 0.0
    };
    let mut melhor: Option<(f32, Toque)> = None;
    arvore.atravessar(soma(p, vezes(n, alcance)), vezes(n, -1.0), alcance * 2.0, |t| {
        let d = (t.distancia - alcance).abs();
        if melhor.is_none_or(|m| d < m.0) && virado(t.face) {
            melhor = Some((d, t));
        }
    });
    melhor.map(|m| m.1).or_else(|| arvore.perto(p, virado)).or_else(|| arvore.perto(p, |_| true))
}

/// O vetor `v` nas medidas do quadro t, b, n (que não precisa ser reto).
fn no_quadro(v: V3, t: V3, b: V3, n: V3) -> V3 {
    let det = ponto(t, cruz(b, n));
    if det.abs() < 1e-6 {
        return [0.0, 0.0, 1.0];
    }
    let r = vezes([ponto(v, cruz(b, n)), ponto(v, cruz(n, t)), ponto(v, cruz(t, b))], 1.0 / det);
    // o relevo não guarda o que aponta para dentro
    unitario([r[0], r[1], r[2].max(0.05)])
}

pub fn pesos(t: [[f32; 2]; 3], p: [f32; 2]) -> [f32; 3] {
    let area = (t[1][0] - t[0][0]) * (t[2][1] - t[0][1]) - (t[2][0] - t[0][0]) * (t[1][1] - t[0][1]);
    let w1 = ((p[0] - t[0][0]) * (t[2][1] - t[0][1]) - (t[2][0] - t[0][0]) * (p[1] - t[0][1])) / area;
    let w2 = ((t[1][0] - t[0][0]) * (p[1] - t[0][1]) - (p[0] - t[0][0]) * (t[1][1] - t[0][1])) / area;
    [1.0 - w1 - w2, w1, w2]
}

/// Cada ponto de uma grade de `n` × `n` que o triângulo cobre.
pub fn varrer(t: [[f32; 2]; 3], n: usize, mut cada: impl FnMut(usize, usize, [f32; 3])) {
    let area = (t[1][0] - t[0][0]) * (t[2][1] - t[0][1]) - (t[2][0] - t[0][0]) * (t[1][1] - t[0][1]);
    if area.abs() <= 1e-12 || !area.is_finite() {
        return;
    }
    let faixa = |k: usize| {
        let (a, b) = (t[0][k].min(t[1][k]).min(t[2][k]), t[0][k].max(t[1][k]).max(t[2][k]));
        ((a - 0.5).ceil().max(0.0) as usize)..((b - 0.5).floor().max(-1.0) + 1.0).min(n as f32) as usize
    };
    for y in faixa(1) {
        for x in faixa(0) {
            let w = pesos(t, [x as f32 + 0.5, y as f32 + 0.5]);
            if w.iter().all(|w| *w >= -1e-5) {
                cada(x, y, w);
            }
        }
    }
}

/// Estica a borda de cada peça para o vazio em volta: a textura reduzida, de longe, não puxa a cor do fundo.
fn espalhar(px: Vec<Option<[u8; 4]>>, lado: usize, vazio: [u8; 4]) -> Vec<[u8; 4]> {
    let mut px = px;
    let mut borda: Vec<usize> = (0..px.len()).filter(|i| px[*i].is_some()).collect();
    for _ in 0..(lado / 64).max(8) {
        let mut nova = Vec::new();
        for i in borda {
            let (x, y) = (i % lado, i / lado);
            for (dx, dy) in [(-1i64, 0i64), (1, 0), (0, -1), (0, 1)] {
                let (a, b) = (x as i64 + dx, y as i64 + dy);
                if a >= 0 && b >= 0 && a < lado as i64 && b < lado as i64 {
                    let j = b as usize * lado + a as usize;
                    if px[j].is_none() {
                        px[j] = px[i];
                        nova.push(j);
                    }
                }
            }
        }
        borda = nova;
    }
    px.into_iter().map(|p| p.unwrap_or(vazio)).collect()
}
