//! A malha: marching cubes, simplificação e o `.glb` com cor por vértice.

use rayon::prelude::*;
use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(Clone, Default)]
pub struct Malha {
    pub pontos: Vec<[f32; 3]>,
    pub faces: Vec<[u32; 3]>,
    /// sRGB de 0 a 1, uma por ponto (vazio = sem cor)
    pub cores: Vec<[f32; 3]>,
}

/// Os 8 cantos do cubo: bit 0 = x, bit 1 = y, bit 2 = z.
fn canto(i: usize) -> [usize; 3] {
    [i & 1, i >> 1 & 1, i >> 2 & 1]
}

/// Cada ponta fica numa aresta do cubo: `(canto, eixo)`.
type Triangulo = [(u8, u8); 3];

/// Para cada combinação de cantos dentro, os triângulos (três arestas `(canto, eixo)` cada).
///
/// A tabela é montada, não copiada: em cada face do cubo, cada grupo de cantos vizinhos de dentro é separado por um
/// segmento; os segmentos se emendam em laços. Dois cubos vizinhos veem a mesma face e decidem igual, inclusive nas
/// faces ambíguas, então a malha fecha.
fn tabela() -> &'static Vec<Vec<Triangulo>> {
    static T: OnceLock<Vec<Vec<Triangulo>>> = OnceLock::new();
    T.get_or_init(|| {
        // as 6 faces, com os cantos no sentido anti-horário para quem olha de fora
        const FACES: [[usize; 4]; 6] = [[0, 4, 6, 2], [1, 3, 7, 5], [0, 1, 5, 4], [2, 6, 7, 3], [0, 2, 3, 1], [4, 5, 7, 6]];
        let aresta = |a: usize, b: usize| (a.min(b) as u8, (a ^ b).trailing_zeros() as u8);
        (0..256usize)
            .map(|caso| {
                let dentro = |c: usize| caso >> c & 1 == 1;
                let mut proxima: HashMap<(u8, u8), (u8, u8)> = HashMap::new();
                for f in FACES {
                    for i in 0..4 {
                        // sai de dentro para fora em i → i+1; volta pela aresta por onde este grupo entrou
                        if dentro(f[i]) && !dentro(f[(i + 1) % 4]) {
                            let mut j = i;
                            while dentro(f[(j + 3) % 4]) {
                                j = (j + 3) % 4;
                            }
                            proxima.insert(aresta(f[i], f[(i + 1) % 4]), aresta(f[(j + 3) % 4], f[j]));
                        }
                    }
                }
                let mut tris = Vec::new();
                while let Some(&ini) = proxima.keys().min() {
                    let mut laco = vec![ini];
                    let mut e = proxima.remove(&ini).expect("laço");
                    while e != ini {
                        laco.push(e);
                        e = proxima.remove(&e).expect("laço");
                    }
                    for i in 1..laco.len() - 1 {
                        tris.push([laco[0], laco[i + 1], laco[i]]);
                    }
                }
                tris
            })
            .collect()
    })
}

/// Marching cubes de um campo `[r][r][r]` (x, y, z): a superfície onde ele passa de `nivel`, em coordenadas da grade.
pub fn cubos(campo: &[f32], r: usize, nivel: f32) -> Malha {
    let t = tabela();
    // os triângulos de cada fatia de x, com cada ponto dito pela aresta da grade em que está
    let fatias: Vec<Vec<[u64; 3]>> = (0..r - 1)
        .into_par_iter()
        .map(|x| {
            let mut s = Vec::new();
            for y in 0..r - 1 {
                for z in 0..r - 1 {
                    let i = |c: [usize; 3]| ((x + c[0]) * r + y + c[1]) * r + z + c[2];
                    let caso = (0..8).filter(|&c| campo[i(canto(c))] > nivel).fold(0, |a, c| a | 1 << c);
                    s.extend(t[caso].iter().map(|tri| tri.map(|(c, eixo)| i(canto(c as usize)) as u64 * 3 + u64::from(eixo))));
                }
            }
            s
        })
        .collect();
    let mut m = Malha::default();
    let mut indice: HashMap<u64, u32> = HashMap::new();
    for tri in fatias.into_iter().flatten() {
        let f = tri.map(|a| {
            *indice.entry(a).or_insert_with(|| {
                let (i, eixo) = ((a / 3) as usize, (a % 3) as usize);
                let passo = [r * r, r, 1][eixo];
                let (a, b) = (campo[i], campo[i + passo]);
                let mut p = [(i / (r * r)) as f32, (i / r % r) as f32, (i % r) as f32];
                p[eixo] += ((nivel - a) / (b - a)).clamp(0.0, 1.0);
                m.pontos.push(p);
                m.pontos.len() as u32 - 1
            })
        });
        m.faces.push(f);
    }
    m
}

fn menos(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| a[i] - b[i])
}

fn vetorial(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

impl Malha {
    fn cantos(&self, f: &[u32; 3]) -> [[f32; 3]; 3] {
        f.map(|i| self.pontos[i as usize])
    }

    /// O volume com sinal: negativo = as faces olham para dentro.
    pub fn volume(&self) -> f64 {
        self.faces
            .iter()
            .map(|f| {
                let [a, b, c] = self.cantos(f);
                let n = vetorial(b, c);
                (0..3).map(|i| f64::from(a[i]) * f64::from(n[i])).sum::<f64>() / 6.0
            })
            .sum()
    }

    pub fn inverter(&mut self) {
        self.faces.iter_mut().for_each(|f| f.swap(1, 2));
    }

    /// Até cerca de `alvo` triângulos (meshoptimizer: junta arestas pelo menor erro e mantém a topologia; os pontos que
    /// ficam são pontos originais). Numa malha que não dá para reduzir tanto, para antes.
    pub fn simplificar(&mut self, alvo: usize) {
        if self.faces.len() <= alvo {
            return;
        }
        let bytes = meshopt::typed_to_bytes(&self.pontos);
        let Ok(v) = meshopt::VertexDataAdapter::new(bytes, 12, 0) else { return };
        let novo = meshopt::simplify(self.faces.as_flattened(), &v, alvo * 3, 1.0, meshopt::SimplifyOptions::None, None);
        if novo.is_empty() {
            return;
        }
        let mut mapa = vec![u32::MAX; self.pontos.len()];
        let (mut pontos, mut cores) = (Vec::new(), Vec::new());
        self.faces = novo
            .as_chunks::<3>()
            .0
            .iter()
            .map(|f| {
                f.map(|i| {
                    let i = i as usize;
                    if mapa[i] == u32::MAX {
                        mapa[i] = pontos.len() as u32;
                        pontos.push(self.pontos[i]);
                        cores.extend(self.cores.get(i));
                    }
                    mapa[i]
                })
            })
            .collect();
        (self.pontos, self.cores) = (pontos, cores);
    }

    /// Normais suaves (média das faces, pesada pela área).
    pub fn normais(&self) -> Vec<[f32; 3]> {
        let mut n = vec![[0f32; 3]; self.pontos.len()];
        for f in &self.faces {
            let [a, b, c] = self.cantos(f);
            let v = vetorial(menos(b, a), menos(c, a));
            for i in f {
                (0..3).for_each(|k| n[*i as usize][k] += v[k]);
            }
        }
        for n in &mut n {
            let t = n.iter().map(|v| v * v).sum::<f32>().sqrt();
            *n = if t > 0.0 { n.map(|v| v / t) } else { [0.0, 1.0, 0.0] };
        }
        n
    }

    /// Um `.glb` com posição, normal e cor. No glTF a cor por ponto é linear; em 16 bits, para os tons escuros não
    /// perderem degraus.
    pub fn glb(&self, gerador: &str) -> Vec<u8> {
        let linear = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        let mut bin = Vec::with_capacity(self.pontos.len() * 32 + self.faces.len() * 12);
        for p in self.pontos.iter().chain(&self.normais()) {
            p.iter().for_each(|v| bin.extend(v.to_le_bytes()));
        }
        let ini_cor = bin.len();
        for c in &self.cores {
            let [r, g, b] = c.map(|v| (linear(v.clamp(0.0, 1.0)) * 65535.0).round() as u16);
            [r, g, b, u16::MAX].iter().for_each(|v| bin.extend(v.to_le_bytes()));
        }
        let ini_faces = bin.len();
        self.faces.as_flattened().iter().for_each(|i| bin.extend(i.to_le_bytes()));
        let n = self.pontos.len();
        let limite = |f: fn(f32, f32) -> f32, z: f32| self.pontos.iter().fold([z; 3], |a, p| std::array::from_fn(|i| f(a[i], p[i])));
        let mut atributos = serde_json::json!({ "POSITION": 0, "NORMAL": 1 });
        let mut acessos = vec![
            serde_json::json!({ "bufferView": 0, "componentType": 5126, "count": n, "type": "VEC3", "min": limite(f32::min, f32::MAX), "max": limite(f32::max, f32::MIN) }),
            serde_json::json!({ "bufferView": 0, "byteOffset": n * 12, "componentType": 5126, "count": n, "type": "VEC3" }),
            serde_json::json!({ "bufferView": 1, "componentType": 5125, "count": self.faces.len() * 3, "type": "SCALAR" }),
        ];
        if !self.cores.is_empty() {
            atributos["COLOR_0"] = 3.into();
            acessos.push(serde_json::json!({ "bufferView": 0, "byteOffset": ini_cor, "componentType": 5123, "normalized": true, "count": n, "type": "VEC4" }));
        }
        let json = serde_json::json!({
            "asset": { "version": "2.0", "generator": gerador },
            "scene": 0, "scenes": [{ "nodes": [0] }], "nodes": [{ "mesh": 0 }],
            "meshes": [{ "primitives": [{ "attributes": atributos, "indices": 2, "material": 0 }] }],
            "materials": [{ "pbrMetallicRoughness": { "metallicFactor": 0.0, "roughnessFactor": 0.9 } }],
            "accessors": acessos,
            "bufferViews": [
                { "buffer": 0, "byteLength": ini_faces, "target": 34962 },
                { "buffer": 0, "byteOffset": ini_faces, "byteLength": bin.len() - ini_faces, "target": 34963 }
            ],
            "buffers": [{ "byteLength": bin.len() }]
        });
        juntar_glb(&json, &bin)
    }
}

/// Cabeçalho, bloco JSON (completado com espaços) e bloco binário.
pub fn juntar_glb(json: &serde_json::Value, bin: &[u8]) -> Vec<u8> {
    let mut j = json.to_string().into_bytes();
    j.resize(j.len().next_multiple_of(4), b' ');
    let b = bin.len().next_multiple_of(4);
    let total = 28 + j.len() + b;
    let mut s = Vec::with_capacity(total);
    for v in [0x4654_6C67u32, 2, total as u32, j.len() as u32, 0x4E4F_534A] {
        s.extend(v.to_le_bytes());
    }
    s.extend(j);
    s.extend((b as u32).to_le_bytes());
    s.extend(0x004E_4942u32.to_le_bytes());
    s.extend(bin);
    s.resize(total, 0);
    s
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Toda aresta tem de aparecer uma vez em cada sentido: a malha é fechada e com as faces para o mesmo lado.
    fn fechada(m: &Malha) -> bool {
        let mut a: HashMap<(u32, u32), i32> = HashMap::new();
        for f in &m.faces {
            for i in 0..3 {
                *a.entry((f[i], f[(i + 1) % 3])).or_default() += 1;
            }
        }
        a.iter().all(|(&(x, y), n)| a.get(&(y, x)) == Some(n))
    }

    #[test]
    fn esfera_fecha_e_tem_o_volume_certo() {
        let r = 48;
        let campo: Vec<f32> = (0..r * r * r)
            .map(|i| {
                let d = [i / (r * r), i / r % r, i % r].map(|v| v as f32 - 23.5);
                16.0 - (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
            })
            .collect();
        let mut m = cubos(&campo, r, 0.0);
        assert!(fechada(&m) && m.faces.len() > 3000);
        let certo = 4.0 / 3.0 * std::f64::consts::PI * 16f64.powi(3);
        assert!((m.volume() - certo).abs() / certo < 0.01, "{} × {certo}", m.volume());
        m.simplificar(1000);
        assert!(m.faces.len() <= 1000 && fechada(&m) && (m.volume() - certo).abs() / certo < 0.02);
        m.cores = vec![[1.0, 0.5, 0.0]; m.pontos.len()];
        let g = m.glb("teste");
        assert_eq!(u32::from_le_bytes(g[8..12].try_into().unwrap()) as usize, g.len());
    }

    /// Ruído: passa por todos os casos, inclusive as faces ambíguas.
    #[test]
    fn ruido_tambem_fecha() {
        let r = 24;
        let mut s = 7u32;
        let campo: Vec<f32> = (0..r * r * r)
            .map(|i| {
                s = s.wrapping_mul(1664525).wrapping_add(1013904223);
                let borda = [i / (r * r), i / r % r, i % r].iter().any(|&v| v == 0 || v == r - 1);
                if borda { -1.0 } else { (s >> 16) as f32 / 65536.0 - 0.5 }
            })
            .collect();
        let m = cubos(&campo, r, 0.0);
        assert!(fechada(&m) && m.volume() > 0.0);
    }
}
