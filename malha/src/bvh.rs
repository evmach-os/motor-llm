//! Achar rápido o triângulo que um raio atravessa ou o ponto mais próximo da superfície.

use crate::conta::*;

struct No {
    min: V3,
    max: V3,
    /// folha: o primeiro triângulo em `ordem`; ramo: o filho da direita (o da esquerda é o seguinte)
    onde: u32,
    /// 0 = ramo
    quantos: u32,
}

pub struct Bvh<'a> {
    pos: &'a [V3],
    faces: &'a [[u32; 3]],
    nos: Vec<No>,
    ordem: Vec<u32>,
}

/// Onde bateu: o triângulo e os pesos dos cantos.
#[derive(Clone, Copy, Debug)]
pub struct Toque {
    pub face: u32,
    pub pesos: [f32; 3],
    pub distancia: f32,
}

impl<'a> Bvh<'a> {
    pub fn nova(pos: &'a [V3], faces: &'a [[u32; 3]]) -> Self {
        let mut b = Self { pos, faces, nos: Vec::new(), ordem: (0..faces.len() as u32).collect() };
        if !faces.is_empty() {
            let meio: Vec<V3> = faces.iter().map(|f| vezes(soma(soma(pos[f[0] as usize], pos[f[1] as usize]), pos[f[2] as usize]), 1.0 / 3.0)).collect();
            b.dividir(0, faces.len(), &meio);
        }
        b
    }

    fn dividir(&mut self, ini: usize, fim: usize, meio: &[V3]) {
        let (mut min, mut max, mut cmin, mut cmax) = ([f32::MAX; 3], [f32::MIN; 3], [f32::MAX; 3], [f32::MIN; 3]);
        for &t in &self.ordem[ini..fim] {
            for k in 0..3 {
                for i in self.faces[t as usize] {
                    let v = self.pos[i as usize][k];
                    (min[k], max[k]) = (min[k].min(v), max[k].max(v));
                }
                let c = meio[t as usize][k];
                (cmin[k], cmax[k]) = (cmin[k].min(c), cmax[k].max(c));
            }
        }
        let eu = self.nos.len();
        self.nos.push(No { min, max, onde: ini as u32, quantos: (fim - ini) as u32 });
        if fim - ini <= 4 {
            return;
        }
        let d = menos(cmax, cmin);
        let eixo = if d[0] >= d[1] && d[0] >= d[2] { 0 } else if d[1] >= d[2] { 1 } else { 2 };
        let corte = (ini + fim) / 2;
        self.ordem[ini..fim].select_nth_unstable_by(corte - ini, |a, b| meio[*a as usize][eixo].total_cmp(&meio[*b as usize][eixo]));
        self.dividir(ini, corte, meio);
        self.nos[eu].onde = self.nos.len() as u32;
        self.nos[eu].quantos = 0;
        self.dividir(corte, fim, meio);
    }

    pub fn cantos(&self, face: u32) -> [V3; 3] {
        self.faces[face as usize].map(|i| self.pos[i as usize])
    }

    /// Todos os toques do segmento `o + t·d`, com `t` de 0 a `ate`.
    pub fn atravessar(&self, o: V3, d: V3, ate: f32, mut cada: impl FnMut(Toque)) {
        if self.nos.is_empty() {
            return;
        }
        let inv = d.map(|x| 1.0 / x);
        let mut pilha = [0u32; 64];
        let mut n = 1;
        while n > 0 {
            n -= 1;
            let i = pilha[n] as usize;
            let no = &self.nos[i];
            let (mut t0, mut t1) = (0f32, ate);
            for k in 0..3 {
                let (a, b) = ((no.min[k] - o[k]) * inv[k], (no.max[k] - o[k]) * inv[k]);
                // `max`/`min` ignoram o NaN do raio que corre no plano da caixa
                (t0, t1) = (t0.max(a.min(b)), t1.min(a.max(b)));
            }
            if t0 > t1 * 1.000_001 + 1e-12 {
                continue;
            }
            if no.quantos == 0 {
                pilha[n] = no.onde;
                pilha[n + 1] = i as u32 + 1;
                n += 2;
                continue;
            }
            for &f in &self.ordem[no.onde as usize..(no.onde + no.quantos) as usize] {
                let [a, b, c] = self.cantos(f);
                let (ab, ac) = (menos(b, a), menos(c, a));
                let p = cruz(d, ac);
                let det = ponto(ab, p);
                if det.abs() < 1e-24 {
                    continue;
                }
                let s = menos(o, a);
                let u = ponto(s, p) / det;
                let q = cruz(s, ab);
                let v = ponto(d, q) / det;
                let t = ponto(ac, q) / det;
                if u >= -1e-5 && v >= -1e-5 && u + v <= 1.000_01 && (0.0..=ate).contains(&t) {
                    cada(Toque { face: f, pesos: [1.0 - u - v, u, v], distancia: t });
                }
            }
        }
    }

    /// O ponto da superfície mais próximo de `p`, entre os triângulos que `serve` aceita.
    pub fn perto(&self, p: V3, serve: impl Fn(u32) -> bool) -> Option<Toque> {
        let mut melhor: Option<Toque> = None;
        let mut d2 = f32::MAX;
        if self.nos.is_empty() {
            return None;
        }
        let longe = |no: &No| (0..3).map(|k| (no.min[k] - p[k]).max(p[k] - no.max[k]).max(0.0).powi(2)).sum::<f32>();
        let mut pilha = [(0u32, 0f32); 64];
        pilha[0] = (0, longe(&self.nos[0]));
        let mut n = 1;
        while n > 0 {
            n -= 1;
            let (i, l) = pilha[n];
            if l >= d2 {
                continue;
            }
            let no = &self.nos[i as usize];
            if no.quantos == 0 {
                let (a, b) = (i + 1, no.onde);
                let (la, lb) = (longe(&self.nos[a as usize]), longe(&self.nos[b as usize]));
                // o mais perto sai primeiro da pilha
                let (x, y) = if la < lb { ((b, lb), (a, la)) } else { ((a, la), (b, lb)) };
                (pilha[n], pilha[n + 1]) = (x, y);
                n += 2;
                continue;
            }
            for &f in &self.ordem[no.onde as usize..(no.onde + no.quantos) as usize] {
                let v = self.cantos(f);
                let pesos = mais_perto(p, v);
                let r = menos(mistura(pesos, v), p);
                let r2 = ponto(r, r);
                if r2 < d2 && serve(f) {
                    d2 = r2;
                    melhor = Some(Toque { face: f, pesos, distancia: r2.sqrt() });
                }
            }
        }
        melhor
    }
}

/// Os pesos do ponto do triângulo mais próximo de `p` (Ericson, Real-Time Collision Detection, 5.1.5).
fn mais_perto(p: V3, [a, b, c]: [V3; 3]) -> [f32; 3] {
    let (ab, ac, ap) = (menos(b, a), menos(c, a), menos(p, a));
    let (d1, d2) = (ponto(ab, ap), ponto(ac, ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return [1.0, 0.0, 0.0];
    }
    let bp = menos(p, b);
    let (d3, d4) = (ponto(ab, bp), ponto(ac, bp));
    if d3 >= 0.0 && d4 <= d3 {
        return [0.0, 1.0, 0.0];
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3).max(f32::MIN_POSITIVE);
        return [1.0 - v, v, 0.0];
    }
    let cp = menos(p, c);
    let (d5, d6) = (ponto(ab, cp), ponto(ac, cp));
    if d6 >= 0.0 && d5 <= d6 {
        return [0.0, 0.0, 1.0];
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6).max(f32::MIN_POSITIVE);
        return [1.0 - w, 0.0, w];
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6)).max(f32::MIN_POSITIVE);
        return [0.0, 1.0 - w, w];
    }
    let k = 1.0 / (va + vb + vc);
    if !k.is_finite() {
        return [1.0, 0.0, 0.0];
    }
    [va * k, vb * k, vc * k]
}
