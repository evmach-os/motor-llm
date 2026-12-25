//! Menos triângulos com o mesmo contorno (meshoptimizer), as quinas vivas e as coordenadas de textura novas (xatlas).

use crate::cena::Cena;
use crate::conta::*;
use std::collections::HashMap;

/// Só pontos e triângulos.
#[derive(Clone, Default)]
pub struct Casca {
    pub pos: Vec<V3>,
    pub faces: Vec<[u32; 3]>,
}

/// Posições, normais e triângulos.
type ComNormais = (Vec<V3>, Vec<V3>, Vec<[u32; 3]>);

impl Casca {
    /// Os pontos repetidos (um por corte de textura) viram um só: sem isso, os cortes prendem a redução.
    pub fn da_cena(c: &Cena) -> Self {
        let mut s = Self::default();
        let mut vistos: HashMap<[u32; 3], u32> = HashMap::with_capacity(c.pos.len());
        // + 0.0: o zero negativo é o mesmo ponto
        let novo: Vec<u32> = c
            .pos
            .iter()
            .map(|p| {
                *vistos.entry(p.map(|x| (x + 0.0).to_bits())).or_insert_with(|| {
                    s.pos.push(*p);
                    s.pos.len() as u32 - 1
                })
            })
            .collect();
        s.faces = c.faces.iter().map(|f| f.map(|i| novo[i as usize])).filter(|f| f[0] != f[1] && f[1] != f[2] && f[0] != f[2]).collect();
        s
    }

    /// Reduz até perto de `alvo` triângulos. Os pontos que ficam se mexem para o melhor lugar.
    pub fn reduzir(&self, alvo: usize) -> Self {
        let mut s = self.clone();
        let mut ind = s.faces.as_flattened().to_vec();
        let n = meshopt::simplify_with_update(&mut ind, &mut s.pos, &mut [], &[], 0, None, alvo * 3, f32::MAX, meshopt::SimplifyOptions::Prune, None);
        ind.truncate(n);
        // só os pontos que sobraram
        let mut novo = vec![u32::MAX; s.pos.len()];
        let mut pos = Vec::new();
        for i in &mut ind {
            let k = &mut novo[*i as usize];
            if *k == u32::MAX {
                *k = pos.len() as u32;
                pos.push(s.pos[*i as usize]);
            }
            *i = *k;
        }
        Self { pos, faces: ind.as_chunks::<3>().0.to_vec() }
    }

    fn normal(&self, f: &[u32; 3]) -> V3 {
        let v = f.map(|i| self.pos[i as usize]);
        unitario(cruz(menos(v[1], v[0]), menos(v[2], v[0])))
    }

    /// Separa os pontos nas quinas mais fechadas que `graus` e dá a cada lado a sua normal, lisa até a quina.
    pub fn com_normais(&self, graus: f32) -> ComNormais {
        let limite = graus.to_radians().cos();
        let nf: Vec<V3> = self.faces.iter().map(|f| self.normal(f)).collect();
        // cada canto começa sozinho; cantos vizinhos por uma aresta suave se juntam
        let mut grupo: Vec<u32> = (0..self.faces.len() as u32 * 3).collect();
        fn raiz(g: &mut [u32], mut i: u32) -> u32 {
            while g[i as usize] != i {
                g[i as usize] = g[g[i as usize] as usize];
                i = g[i as usize];
            }
            i
        }
        // aresta → (triângulo, canto de cada ponta)
        type DeQuem = Vec<(u32, u32, u32)>;
        let mut arestas: HashMap<(u32, u32), DeQuem> = HashMap::with_capacity(self.faces.len() * 2);
        for (t, f) in self.faces.iter().enumerate() {
            for k in 0..3 {
                let (a, b) = (f[k], f[(k + 1) % 3]);
                let (ca, cb) = ((t * 3 + k) as u32, (t * 3 + (k + 1) % 3) as u32);
                let (chave, par) = if a < b { ((a, b), (ca, cb)) } else { ((b, a), (cb, ca)) };
                arestas.entry(chave).or_default().push((t as u32, par.0, par.1));
            }
        }
        for v in arestas.values() {
            // três ou mais triângulos na mesma aresta: não dá para saber quem é vizinho de quem
            if let [x, y] = v[..]
                && ponto(nf[x.0 as usize], nf[y.0 as usize]) > limite
            {
                for (i, j) in [(x.1, y.1), (x.2, y.2)] {
                    let (i, j) = (raiz(&mut grupo, i), raiz(&mut grupo, j));
                    grupo[i.max(j) as usize] = i.min(j);
                }
            }
        }
        let (mut pos, mut nor, mut faces) = (Vec::new(), Vec::<V3>::new(), self.faces.clone());
        let mut novo: HashMap<u32, u32> = HashMap::new();
        for (t, f) in self.faces.iter().enumerate() {
            let v = f.map(|i| self.pos[i as usize]);
            let area = tamanho(cruz(menos(v[1], v[0]), menos(v[2], v[0])));
            for k in 0..3 {
                let g = raiz(&mut grupo, (t * 3 + k) as u32);
                let i = *novo.entry(g).or_insert_with(|| {
                    pos.push(v[k]);
                    nor.push([0.0; 3]);
                    pos.len() as u32 - 1
                });
                // pesa pelo ângulo, para o recorte em triângulos não mudar a normal, e pela área, para a face grande ficar plana: o relevo
                // só corrige bem o que dobra pouco, e cada programa mistura as normais de um jeito
                let (a, b) = (unitario(menos(v[(k + 1) % 3], v[k])), unitario(menos(v[(k + 2) % 3], v[k])));
                let peso = ponto(a, b).clamp(-1.0, 1.0).acos() * area;
                nor[i as usize] = soma(nor[i as usize], vezes(nf[t], peso));
                faces[t][k] = i;
            }
        }
        nor.iter_mut().for_each(|n| *n = unitario(*n));
        (pos, nor, faces)
    }
}

#[repr(C)]
struct Aberta {
    atlas: *mut std::ffi::c_void,
    vertices: u32,
    indices: u32,
    largura: u32,
    altura: u32,
}

unsafe extern "C" {
    fn malha_abrir(pontos: *const f32, normais: *const f32, n: u32, indices: *const u32, ni: u32, lado: u32, folga: u32, saida: *mut Aberta) -> i32;
    fn malha_copiar(s: *const Aberta, uv: *mut f32, origem: *mut u32, quadro: *mut i32, indices: *mut u32);
    fn malha_soltar(s: *mut Aberta);
}

/// A malha com coordenadas de textura e tangentes novas, ainda sem material.
pub fn abrir_textura(c: &Casca, graus: f32) -> Result<Cena, String> {
    let (pos, nor, faces) = c.com_normais(graus);
    let mut a = Aberta { atlas: std::ptr::null_mut(), vertices: 0, indices: 0, largura: 0, altura: 0 };
    // as coordenadas servem a qualquer tamanho de textura. O vão entre as peças: 2 pontos numa textura de 512, 8 na de 2048
    let (lado, folga) = (2048, 8);
    // SAFETY: os ponteiros são de vetores vivos, com os tamanhos informados, e todo índice é menor que `pos.len()`.
    let r = unsafe { malha_abrir(pos.as_ptr().cast(), nor.as_ptr().cast(), pos.len() as u32, faces.as_ptr().cast(), faces.len() as u32 * 3, lado, folga, &raw mut a) };
    if r != 0 {
        return Err("não deu para abrir a textura desta malha".into());
    }
    let n = a.vertices as usize;
    let (mut uv, mut origem, mut quadro) = (vec![[0f32; 2]; n], vec![0u32; n], vec![0i32; n]);
    let mut ind = vec![0u32; a.indices as usize];
    // SAFETY: os destinos têm exatamente os tamanhos que `malha_abrir` devolveu; depois de solto, `a` não é mais usado.
    unsafe {
        malha_copiar(&raw const a, uv.as_mut_ptr().cast(), origem.as_mut_ptr(), quadro.as_mut_ptr(), ind.as_mut_ptr());
        malha_soltar(&raw mut a);
    }
    let (l, h) = (a.largura as f32, a.altura as f32);
    let mut s = Cena {
        pos: origem.iter().map(|i| pos[*i as usize]).collect(),
        nor: origem.iter().map(|i| nor[*i as usize]).collect(),
        uv: uv.iter().map(|p| [p[0] / l, p[1] / h]).collect(),
        // o triângulo que o xatlas deixou de fora não tem área: não aparece
        faces: ind.as_chunks::<3>().0.iter().filter(|f| f.iter().all(|i| quadro[*i as usize] >= 0)).copied().collect(),
        ..Default::default()
    };
    s.mat = vec![0; s.faces.len()];
    tangentes(&mut s);
    Ok(s)
}

/// As tangentes do padrão do glTF (MikkTSpace): o relevo gravado aqui aparece igual no jogo e no Blender.
fn tangentes(c: &mut Cena) {
    struct G<'a>(&'a Cena, Vec<[f32; 4]>);
    impl mikktspace::Geometry for G<'_> {
        fn num_faces(&self) -> usize {
            self.0.faces.len()
        }
        fn num_vertices_of_face(&self, _: usize) -> usize {
            3
        }
        fn position(&self, f: usize, v: usize) -> V3 {
            self.0.pos[self.0.faces[f][v] as usize]
        }
        fn normal(&self, f: usize, v: usize) -> V3 {
            self.0.nor[self.0.faces[f][v] as usize]
        }
        fn tex_coord(&self, f: usize, v: usize) -> [f32; 2] {
            self.0.uv[self.0.faces[f][v] as usize]
        }
        fn set_tangent_encoded(&mut self, t: [f32; 4], f: usize, v: usize) {
            self.1[f * 3 + v] = t;
        }
    }
    let mut g = G(c, vec![[1.0, 0.0, 0.0, 1.0]; c.faces.len() * 3]);
    mikktspace::generate_tangents(&mut g);
    let cantos = g.1;
    // o mesmo ponto com duas tangentes vira dois
    let mut novo: HashMap<(u32, [u32; 4]), u32> = HashMap::new();
    let mut s = Cena { faces: c.faces.clone(), mat: std::mem::take(&mut c.mat), ..Default::default() };
    for (t, f) in s.faces.iter_mut().enumerate() {
        for (k, i) in f.iter_mut().enumerate() {
            let tan = cantos[t * 3 + k];
            let v = *i as usize;
            *i = *novo.entry((*i, tan.map(f32::to_bits))).or_insert_with(|| {
                s.pos.push(c.pos[v]);
                s.nor.push(c.nor[v]);
                s.uv.push(c.uv[v]);
                s.tan.push(tan);
                s.pos.len() as u32 - 1
            });
        }
    }
    *c = s;
}
