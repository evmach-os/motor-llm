//! A superfície pronta para olhar: em cada ponto de cada triângulo, a cor, o metal, a rugosidade e para onde ele aponta.

use crate::cena::{Cena, Material, Textura};
use crate::conta::*;

#[derive(Clone, Copy, Default)]
pub struct Ponto {
    pub cor: V3,
    pub metal: f32,
    pub rugosidade: f32,
    pub oclusao: f32,
    pub emissao: V3,
    pub normal: V3,
}

pub struct Pintada<'a> {
    pub cena: &'a Cena,
    texturas: Vec<Option<Textura>>,
    /// as imagens usadas como cor, para a que serve às duas coisas
    cores: Vec<Option<Textura>>,
}

impl<'a> Pintada<'a> {
    pub fn nova(cena: &'a Cena) -> Self {
        let usos = |f: &dyn Fn(&Material) -> [Option<usize>; 3]| {
            let mut v: Vec<bool> = vec![false; cena.imagens.len()];
            cena.materiais.iter().flat_map(f).flatten().for_each(|i| v[i] = true);
            v
        };
        let montar = |v: Vec<bool>, cor: bool| cena.imagens.iter().zip(v).map(|(im, usa)| usa.then(|| Textura::nova(im, cor))).collect();
        Self {
            cena,
            texturas: montar(usos(&|m| [m.tex_mr, m.tex_relevo, m.tex_oclusao]), false),
            cores: montar(usos(&|m| [m.tex_cor, m.tex_emissao, None]), true),
        }
    }

    /// O maior lado de textura do modelo, ou 0.
    pub fn maior_textura(&self) -> usize {
        self.cena.imagens.iter().map(|i| i.largura.max(i.altura)).max().unwrap_or(0)
    }

    /// Quantos pontos de textura há em cada unidade de `area` deste triângulo (a raiz é a redução a usar).
    pub fn densidade(&self, face: u32, area: f32) -> f32 {
        let m = self.material(face);
        let Some((l, a)) = m.tex_cor.and_then(|i| self.cores[i].as_ref()).or(m.tex_mr.or(m.tex_relevo).and_then(|i| self.texturas[i].as_ref())).map(Textura::lados) else { return 1.0 };
        let t = self.cena.faces[face as usize].map(|i| self.cena.uv[i as usize]);
        let d = ((t[1][0] - t[0][0]) * (t[2][1] - t[0][1]) - (t[2][0] - t[0][0]) * (t[1][1] - t[0][1])).abs();
        (d * (l * a) as f32 / area.max(1e-12)).sqrt()
    }

    fn material(&self, face: u32) -> &Material {
        &self.cena.materiais[self.cena.mat[face as usize] as usize]
    }

    pub fn ver(&self, face: u32, pesos: [f32; 3], reduzir: f32) -> Ponto {
        let c = self.cena;
        let f = c.faces[face as usize].map(|i| i as usize);
        let m = self.material(face);
        let uv = mistura(pesos, f.map(|i| c.uv[i]));
        let dado = |t: Option<usize>| t.and_then(|i| self.texturas[i].as_ref()).map(|t| t.ver(uv, reduzir));
        let cor = |t: Option<usize>| t.and_then(|i| self.cores[i].as_ref()).map_or([1.0; 4], |t| t.ver(uv, reduzir));
        let base = cor(m.tex_cor);
        let tinta = if c.cor.is_empty() { [1.0; 4] } else { mistura(pesos, f.map(|i| c.cor[i])) };
        let mr = dado(m.tex_mr).unwrap_or([1.0; 4]);
        let em = cor(m.tex_emissao);
        let mut normal = unitario(mistura(pesos, f.map(|i| c.nor[i])));
        if let Some(r) = dado(m.tex_relevo) {
            let r = [(r[0] * 2.0 - 1.0) * m.forca_relevo, (r[1] * 2.0 - 1.0) * m.forca_relevo, r[2] * 2.0 - 1.0];
            let (t, b) = self.base_da_textura(f, pesos, normal);
            normal = unitario(soma(soma(vezes(t, r[0]), vezes(b, r[1])), vezes(normal, r[2])));
        }
        Ponto {
            cor: std::array::from_fn(|k| base[k] * m.cor[k] * tinta[k]),
            metal: (mr[2] * m.metal).clamp(0.0, 1.0),
            rugosidade: (mr[1] * m.rugosidade).clamp(0.0, 1.0),
            oclusao: 1.0 + (dado(m.tex_oclusao).map_or(1.0, |o| o[0]) - 1.0) * m.forca_oclusao,
            emissao: std::array::from_fn(|k| em[k] * m.emissao[k]),
            normal,
        }
    }

    /// Para que lado a textura anda, na superfície: a tangente e a outra.
    fn base_da_textura(&self, f: [usize; 3], pesos: [f32; 3], n: V3) -> (V3, V3) {
        let c = self.cena;
        if !c.tan.is_empty() {
            let t = mistura(pesos, f.map(|i| c.tan[i]));
            let d = unitario([t[0], t[1], t[2]]);
            return (d, vezes(cruz(n, d), if t[3] < 0.0 { -1.0 } else { 1.0 }));
        }
        let (p, u) = (f.map(|i| c.pos[i]), f.map(|i| c.uv[i]));
        let (e1, e2) = (menos(p[1], p[0]), menos(p[2], p[0]));
        let (a, b) = ([u[1][0] - u[0][0], u[1][1] - u[0][1]], [u[2][0] - u[0][0], u[2][1] - u[0][1]]);
        let det = a[0] * b[1] - b[0] * a[1];
        let s = if det < 0.0 { -1.0 } else { 1.0 };
        let t = vezes(menos(vezes(e1, b[1]), vezes(e2, a[1])), s);
        let t = unitario(menos(t, vezes(n, ponto(t, n))));
        // o V do glTF desce: a segunda direção é a do V crescente, e o relevo do glTF aponta para o lado contrário dela
        (t, vezes(cruz(n, t), s))
    }
}
