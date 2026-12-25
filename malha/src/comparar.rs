//! O quanto a versão otimizada parece com a original: as duas são desenhadas dos mesmos ângulos, com a mesma luz e no tamanho em
//! que vão aparecer no jogo, e comparadas ponto a ponto.

use crate::assar::varrer;
use crate::bvh::Bvh;
use crate::conta::*;
use crate::pintada::Pintada;
use rayon::prelude::*;

/// De 0 a 1 (1 = igual).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Nota {
    /// pontos da imagem sem diferença que se veja
    pub imagem: f32,
    /// a silhueta: a área que as duas cobrem juntas
    pub contorno: f32,
    /// o quanto a superfície saiu do lugar, no pior ponto, em relação ao tamanho do objeto
    pub desvio: f32,
}

/// Diferença de cor que o olho começa a notar, no OKLab.
const DA_PARA_VER: f32 = 0.04;

/// Os 26 ângulos: faces, arestas e cantos de um cubo.
pub fn angulos() -> Vec<V3> {
    (0..27).map(|i| [(i % 3) as f32 - 1.0, (i / 3 % 3) as f32 - 1.0, (i / 9) as f32 - 1.0]).filter(|v| *v != [0.0; 3]).map(unitario).collect()
}

/// Uma foto: cada ponto traz a cor já vezes a cobertura, e a cobertura (0 = fundo).
pub struct Foto {
    pub lado: usize,
    pub px: Vec<[f32; 4]>,
}

/// De onde e com que tamanho olhar.
#[derive(Clone, Copy)]
pub struct Camera {
    pub centro: V3,
    /// o maior lado do objeto
    pub maior: f32,
    /// quantos pontos da tela o maior lado ocupa
    pub tamanho: usize,
}

impl Camera {
    pub fn de(caixa: (V3, V3), tamanho: usize) -> Self {
        let d = menos(caixa.1, caixa.0);
        Self { centro: vezes(soma(caixa.0, caixa.1), 0.5), maior: d[0].max(d[1]).max(d[2]).max(1e-20), tamanho }
    }
}

/// A luz que chega de uma direção: céu claro em cima, chão escuro, e uma janela de frente. `aspero` borra.
fn ambiente(d: V3, aspero: f32) -> V3 {
    let ceu = 0.5 + 0.5 * (d[1] / (0.25 + aspero)).clamp(-1.0, 1.0);
    let janela = (ponto(d, [0.408, 0.408, 0.816]).max(0.0)).powf(2.0 + 60.0 * (1.0 - aspero).powi(3)) * (0.5 + 1.5 * (1.0 - aspero));
    let k = 0.18 + 0.75 * ceu;
    [k * 0.97 + janela, k + janela * 0.97, k * 1.04 + janela * 0.92]
}

impl Foto {
    /// A mesma foto com o lado dividido por `k`. A original vista de longe se tira assim, da foto grande: a textura reduzida dela
    /// mistura peças vizinhas, e o defeito passaria por diferença.
    pub fn menor(&self, k: usize) -> Self {
        let lado = self.lado / k;
        let px = (0..lado * lado)
            .into_par_iter()
            .map(|i| {
                let mut s = [0f32; 4];
                for j in 0..k * k {
                    let p = self.px[(i / lado * k + j / k) * self.lado + i % lado * k + j % k];
                    (0..4).for_each(|c| s[c] += p[c] / (k * k) as f32);
                }
                s
            })
            .collect();
        Self { lado, px }
    }
}

/// `d`: de onde a câmera olha (do objeto para ela). `natural`: usa a textura inteira, sem as versões reduzidas.
pub fn fotografar(m: &Pintada<'_>, cam: &Camera, d: V3, natural: bool) -> Foto {
    let c = m.cena;
    let cima = if d[1].abs() > 0.99 { [0.0, 0.0, -d[1].signum()] } else { [0.0, 1.0, 0.0] };
    let dir = unitario(cruz(cima, d));
    let cima = cruz(d, dir);
    // o objeto pequeno na tela precisa de mais amostras: a borda pesa mais nele
    let q = match cam.tamanho {
        ..240 => 8,
        240..720 => 4,
        _ => 2,
    };
    // a diagonal cabe inteira
    let lado = cam.tamanho * 7 / 4;
    let n = lado * q;
    let escala = (cam.tamanho * q) as f32 / cam.maior;
    let tela: Vec<V3> = c
        .pos
        .iter()
        .map(|p| {
            let p = menos(*p, cam.centro);
            [n as f32 / 2.0 + ponto(p, dir) * escala, n as f32 / 2.0 - ponto(p, cima) * escala, ponto(p, d)]
        })
        .collect();
    let mut fundo = vec![(f32::MIN, u32::MAX, [0f32; 2]); n * n];
    for (t, f) in c.faces.iter().enumerate() {
        let v = f.map(|i| tela[i as usize]);
        // as costas não se desenham, como no jogo
        if (v[1][0] - v[0][0]) * (v[2][1] - v[0][1]) - (v[2][0] - v[0][0]) * (v[1][1] - v[0][1]) >= 0.0 {
            continue;
        }
        varrer(v.map(|p| [p[0], p[1]]), n, |x, y, w| {
            let z = w[0] * v[0][2] + w[1] * v[1][2] + w[2] * v[2][2];
            let q = &mut fundo[y * n + x];
            if z > q.0 {
                *q = (z, t as u32, [w[1], w[2]]);
            }
        });
    }
    let luz = |x: usize| -> Option<V3> {
        let (_, t, w) = fundo[x];
        if t == u32::MAX {
            return None;
        }
        let v = c.faces[t as usize].map(|i| tela[i as usize]);
        let area = ((v[1][0] - v[0][0]) * (v[2][1] - v[0][1]) - (v[2][0] - v[0][0]) * (v[1][1] - v[0][1])).abs();
        let p = m.ver(t, [1.0 - w[0] - w[1], w[0], w[1]], if natural { 1.0 } else { m.densidade(t, area * 4.0 / (q * q) as f32) });
        // no quadro da câmera: a luz acompanha quem olha, e todo ângulo fica bem iluminado
        let r = [ponto(p.normal, dir), ponto(p.normal, cima), ponto(p.normal, d)];
        let vista = r[2].max(0.0);
        let reflexo = [2.0 * r[2] * r[0], 2.0 * r[2] * r[1], 2.0 * r[2] * r[2] - 1.0];
        let (difusa, especular) = (ambiente(r, 1.0), ambiente(reflexo, p.rugosidade));
        let borda = (1.0 - vista).powi(5) * (1.0 - p.rugosidade);
        Some(std::array::from_fn(|k| {
            let f0 = 0.04 * (1.0 - p.metal) + p.cor[k] * p.metal;
            let l = (p.cor[k] * (1.0 - p.metal) * difusa[k] + (f0 + (1.0 - f0) * borda) * especular[k]) * p.oclusao + p.emissao[k];
            l.min(1.0)
        }))
    };
    let px = (0..lado * lado)
        .into_par_iter()
        .map(|i| {
            let (mut s, peso) = ([0f32; 4], 1.0 / (q * q) as f32);
            for v in (0..q * q).filter_map(|j| luz((i / lado * q + j / q) * n + i % lado * q + j % q)) {
                (0..3).for_each(|k| s[k] += v[k] * peso);
                s[3] += peso;
            }
            s
        })
        .collect();
    Foto { lado, px }
}

fn oklab(c: V3) -> V3 {
    let l = (0.412_221_46 * c[0] + 0.536_332_55 * c[1] + 0.051_445_995 * c[2]).cbrt();
    let m = (0.211_903_5 * c[0] + 0.680_699_5 * c[1] + 0.107_396_96 * c[2]).cbrt();
    let s = (0.088_302_46 * c[0] + 0.281_718_85 * c[1] + 0.629_978_7 * c[2]).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

/// (pontos iguais, pontos do objeto, área que só uma das duas cobre, área das duas juntas)
fn diferenca(a: &Foto, b: &Foto) -> (u64, u64, f64, f64) {
    let n = a.lado;
    // sobre um cinza médio, como o objeto na frente de um cenário
    let cores = |f: &Foto| -> Vec<V3> { f.px.par_iter().map(|p| oklab(std::array::from_fn(|k| p[k] + 0.2 * (1.0 - p[3])))).collect() };
    let (ca, cb) = (cores(a), cores(b));
    // o vizinho também serve: o olho não vê meio ponto de deslocamento
    let igual = |x: &[V3], y: &[V3], i: usize| {
        let (px, py) = (i % n, i / n);
        (py.saturating_sub(1)..(py + 2).min(n)).any(|v| {
            (px.saturating_sub(1)..(px + 2).min(n)).any(|u| {
                let d = menos(x[i], y[v * n + u]);
                ponto(d, d) < DA_PARA_VER * DA_PARA_VER
            })
        })
    };
    (0..n * n)
        .into_par_iter()
        .filter(|i| a.px[*i][3] > 0.0 || b.px[*i][3] > 0.0)
        .map(|i| {
            let (x, y) = (a.px[i][3], b.px[i][3]);
            ((igual(&ca, &cb, i) && igual(&cb, &ca, i)) as u64, 1, (x - y).abs() as f64, x.max(y) as f64)
        })
        .reduce(|| (0, 0, 0.0, 0.0), |a, b| (a.0 + b.0, a.1 + b.1, a.2 + b.2, a.3 + b.3))
}

/// `imagem` e `contorno` de uma vez: as fotos já trazem os dois. `salto`: usa um a cada tantos ângulos.
pub fn comparar(alta: &[Foto], baixa: &Pintada<'_>, cam: &Camera, salto: usize) -> (f32, f32) {
    let (mut iguais, mut todos, mut fora, mut area) = (0, 0, 0.0, 0.0);
    for (a, d) in alta.iter().zip(angulos()).step_by(salto) {
        let r = diferenca(a, &fotografar(baixa, cam, d, false));
        iguais += r.0;
        todos += r.1;
        fora += r.2;
        area += r.3;
    }
    (iguais as f32 / todos.max(1) as f32, (1.0 - fora / f64::max(area, 1e-9)) as f32)
}

/// O pior e o milésimo pior ponto: o quanto uma superfície está longe da outra, nos dois sentidos.
pub fn desvio(pos_a: &[V3], a: &Bvh<'_>, pos_b: &[V3], b: &Bvh<'_>, faces_b: usize) -> (f32, f32) {
    let ate = |p: V3, s: &Bvh<'_>| s.perto(p, |_| true).map_or(0.0, |t| t.distancia);
    // os pontos da alta já cobrem tudo; na baixa, que tem poucos, vale também o meio dos triângulos
    let meio = (0..faces_b as u32).into_par_iter().flat_map_iter(|f| {
        let v = b.cantos(f);
        [[1.0 / 3.0; 3], [0.5, 0.5, 0.0], [0.0, 0.5, 0.5], [0.5, 0.0, 0.5]].map(|w| mistura(w, v))
    });
    let mut d: Vec<f32> = pos_a.par_iter().map(|p| ate(*p, b)).chain(pos_b.par_iter().map(|p| ate(*p, a))).chain(meio.map(|p| ate(p, a))).collect();
    if d.is_empty() {
        return (0.0, 0.0);
    }
    let k = d.len() - 1 - d.len() / 1000;
    let milesimo = *d.select_nth_unstable_by(k, f32::total_cmp).1;
    (d.iter().copied().fold(0.0, f32::max), milesimo)
}
