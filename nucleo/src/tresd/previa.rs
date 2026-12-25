//! A prévia dos modelos feitos neste computador: um desenho simples na CPU, de frente e um pouco de lado, com a cor por
//! vértice ou a textura de cor do `.glb`. (Os das APIs já trazem a deles.)

use super::glb;
use serde_json::Value;

type V3 = [f32; 3];

/// Os números de um acessor, em linhas de `n` colunas, com os inteiros já normalizados (menos os índices).
fn acessor(g: &glb::Glb<'_>, i: &Value, n: usize, normalizar: bool) -> Option<Vec<f32>> {
    let a = g.json["accessors"].get(i.as_u64()? as usize)?;
    let v = g.json["bufferViews"].get(a["bufferView"].as_u64()? as usize)?;
    let colunas = match a["type"].as_str()? {
        "SCALAR" => 1,
        "VEC2" => 2,
        "VEC3" => 3,
        "VEC4" => 4,
        _ => return None,
    };
    let (tam, max) = match a["componentType"].as_u64()? {
        5121 => (1, 255.0),
        5123 => (2, 65535.0),
        5125 => (4, 1.0),
        5126 => (4, 1.0),
        _ => return None,
    };
    let real = a["componentType"].as_u64() == Some(5126);
    let passo = v["byteStride"].as_u64().unwrap_or((colunas * tam) as u64) as usize;
    let ini = (v["byteOffset"].as_u64().unwrap_or(0) + a["byteOffset"].as_u64().unwrap_or(0)) as usize;
    let quantos = a["count"].as_u64()? as usize;
    if colunas < n || quantos > 100_000_000 {
        return None;
    }
    let mut saida = Vec::new();
    for k in 0..quantos {
        for c in 0..n {
            let p = k.checked_mul(passo)?.checked_add(ini)?.checked_add(c * tam)?;
            let b = g.bin.get(p..p.checked_add(tam)?)?;
            saida.push(match (tam, real) {
                (1, _) => b[0] as f32 / if normalizar { max } else { 1.0 },
                (2, _) => u16::from_le_bytes([b[0], b[1]]) as f32 / if normalizar { max } else { 1.0 },
                (_, true) => f32::from_le_bytes([b[0], b[1], b[2], b[3]]),
                // índices até 16,7 milhões cabem exatos num f32; acima disso não há prévia
                _ => Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]])).filter(|x| *x < 1 << 24)? as f32,
            });
        }
    }
    Some(saida)
}

struct Peca {
    pontos: Vec<V3>,
    faces: Vec<[usize; 3]>,
    cores: Option<Vec<V3>>,
    uv: Option<Vec<[f32; 2]>>,
}

fn linear(c: u8) -> f32 {
    let c = c as f32 / 255.0;
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn srgb(c: f32) -> u8 {
    let c = c.clamp(0.0, 1.0);
    let c = if c <= 0.0031308 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
    (c * 255.0 + 0.5) as u8
}

/// PNG quadrado com fundo transparente; `None` = o modelo tem algo que este desenho não entende.
pub(super) fn desenhar(b: &[u8], lado: usize) -> Option<Vec<u8>> {
    let g = glb::abrir(b).ok()?;
    let mut pecas = Vec::new();
    for p in g.json["meshes"].as_array()?.iter().flat_map(|m| m["primitives"].as_array().into_iter().flatten()) {
        let at = &p["attributes"];
        let pontos: Vec<V3> = acessor(&g, &at["POSITION"], 3, false)?.as_chunks::<3>().0.to_vec();
        let indices: Vec<usize> = match &p["indices"] {
            Value::Null => (0..pontos.len()).collect(),
            i => acessor(&g, i, 1, false)?.into_iter().map(|x| x as usize).collect(),
        };
        let faces: Vec<[usize; 3]> = indices.as_chunks::<3>().0.iter().copied().filter(|f| f.iter().all(|i| *i < pontos.len())).collect();
        let cores = acessor(&g, &at["COLOR_0"], 3, true).map(|c| c.as_chunks::<3>().0.to_vec()).filter(|c| c.len() == pontos.len());
        let uv = acessor(&g, &at["TEXCOORD_0"], 2, true).map(|c| c.as_chunks::<2>().0.to_vec()).filter(|c| c.len() == pontos.len());
        pecas.push(Peca { pontos, faces, cores, uv });
    }
    let textura = glb::texturas(b).into_iter().find(|t| t.nome == "cor").and_then(|t| image::load_from_memory(&t.bytes).ok()).map(|t| t.to_rgb8());

    // a frente do glTF é +Z: gira 30° para o lado e 20° para cima
    let ((sy, cy), (sx, cx)) = (30f32.to_radians().sin_cos(), 20f32.to_radians().sin_cos());
    let girar = |p: V3| -> V3 {
        let (x, z) = (p[0] * cy - p[2] * sy, p[0] * sy + p[2] * cy);
        [x, p[1] * cx - z * sx, p[1] * sx + z * cx]
    };
    let (mut min, mut max) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in &mut pecas {
        for v in &mut p.pontos {
            *v = girar(*v);
            for k in 0..3 {
                (min[k], max[k]) = (min[k].min(v[k]), max[k].max(v[k]));
            }
        }
    }
    let maior = (max[0] - min[0]).max(max[1] - min[1]);
    if !(maior.is_finite() && maior > 0.0) {
        return None;
    }
    // desenha no dobro e reduz: bordas lisas
    let n = lado * 2;
    let escala = n as f32 * 0.9 / maior;
    let na_tela = |v: V3| [n as f32 / 2.0 + (v[0] - (min[0] + max[0]) / 2.0) * escala, n as f32 / 2.0 - (v[1] - (min[1] + max[1]) / 2.0) * escala, v[2]];
    let (mut fundo, mut img) = (vec![f32::MIN; n * n], image::RgbaImage::new(n as u32, n as u32));
    for p in &pecas {
        for f in &p.faces {
            let v = f.map(|i| p.pontos[i]);
            let (a, b) = ([v[1][0] - v[0][0], v[1][1] - v[0][1], v[1][2] - v[0][2]], [v[2][0] - v[0][0], v[2][1] - v[0][1], v[2][2] - v[0][2]]);
            let nor = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
            let comp = (nor[0] * nor[0] + nor[1] * nor[1] + nor[2] * nor[2]).sqrt();
            let t = v.map(na_tela);
            let area = (t[1][0] - t[0][0]) * (t[2][1] - t[0][1]) - (t[2][0] - t[0][0]) * (t[1][1] - t[0][1]);
            if !(comp > 0.0 && area.abs() > 1e-9) {
                continue;
            }
            // as duas faces recebem luz: há modelos com partes viradas ao contrário
            let s = if nor[2] < 0.0 { -1.0 } else { 1.0 } / comp;
            let luz = 0.35 + 0.75 * ((nor[0] * -0.4 + nor[1] * 0.6 + nor[2] * 0.69) * s).max(0.0);
            let faixa = |k: usize| {
                let (lo, hi) = (t[0][k].min(t[1][k]).min(t[2][k]), t[0][k].max(t[1][k]).max(t[2][k]));
                (lo - 0.5).ceil().max(0.0) as usize..((hi - 0.5).floor().max(-1.0) + 1.0).min(n as f32) as usize
            };
            for y in faixa(1) {
                for x in faixa(0) {
                    let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                    let w1 = ((px - t[0][0]) * (t[2][1] - t[0][1]) - (t[2][0] - t[0][0]) * (py - t[0][1])) / area;
                    let w2 = ((t[1][0] - t[0][0]) * (py - t[0][1]) - (px - t[0][0]) * (t[1][1] - t[0][1])) / area;
                    let w = [1.0 - w1 - w2, w1, w2];
                    let z = w[0] * t[0][2] + w[1] * t[1][2] + w[2] * t[2][2];
                    if w.iter().any(|w| *w < -1e-4) || z <= fundo[y * n + x] {
                        continue;
                    }
                    fundo[y * n + x] = z;
                    let cor = if let (Some(im), Some(uv)) = (&textura, &p.uv) {
                        let c = |k: usize| (0..3).map(|i| w[i] * uv[f[i]][k]).sum::<f32>().rem_euclid(1.0);
                        let q = im.get_pixel(((c(0) * im.width() as f32) as u32).min(im.width() - 1), ((c(1) * im.height() as f32) as u32).min(im.height() - 1));
                        q.0.map(linear)
                    } else if let Some(c) = &p.cores {
                        [0, 1, 2].map(|k| (0..3).map(|i| w[i] * c[f[i]][k]).sum())
                    } else {
                        [0.6; 3]
                    };
                    let c = cor.map(|c| srgb(c * luz));
                    img.put_pixel(x as u32, y as u32, image::Rgba([c[0], c[1], c[2], 255]));
                }
            }
        }
    }
    let img = image::imageops::resize(&img, lado as u32, lado as u32, image::imageops::FilterType::Triangle);
    let mut saida = std::io::Cursor::new(Vec::new());
    img.write_to(&mut saida, image::ImageFormat::Png).ok()?;
    Some(saida.into_inner())
}
