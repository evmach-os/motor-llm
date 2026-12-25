//! O movimento extraído (por `corpo.rs` ou pelo programa do GEM-X) vira animação: na cadência pedida, com os pés no chão, começando de frente, no lugar e
//! emendada se for o caso; e daí o GLB (só o esqueleto) e o BVH.
//!
//! Metros, Y para cima, a pessoa de frente para +Z e a esquerda dela em +X, como no glTF.

use serde_json::json;
use std::f32::consts::FRAC_PI_2;

pub(super) type V3 = [f32; 3];
/// x, y, z, w
pub(super) type Q4 = [f32; 4];
type M3 = [[f32; 3]; 3];

const FPS_ENTRADA: f32 = 30.0;

pub(super) fn soma(a: V3, b: V3) -> V3 {
    std::array::from_fn(|i| a[i] + b[i])
}

pub(super) fn menos(a: V3, b: V3) -> V3 {
    std::array::from_fn(|i| a[i] - b[i])
}

pub(super) fn vezes(a: Q4, b: Q4) -> Q4 {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

pub(super) fn inverso(q: Q4) -> Q4 {
    [-q[0], -q[1], -q[2], q[3]]
}

pub(super) fn unitario(q: Q4) -> Q4 {
    let n = q.iter().map(|x| x * x).sum::<f32>().sqrt();
    if n > 1e-6 { q.map(|x| x / n) } else { [0.0, 0.0, 0.0, 1.0] }
}

pub(super) fn girar(q: Q4, v: V3) -> V3 {
    let r = vezes(vezes(q, [v[0], v[1], v[2], 0.0]), inverso(q));
    [r[0], r[1], r[2]]
}

/// Pelo caminho mais curto.
pub(super) fn misturar(a: Q4, b: Q4, k: f32) -> Q4 {
    let mut cos: f32 = (0..4).map(|i| a[i] * b[i]).sum();
    let b = if cos < 0.0 { b.map(|x| -x) } else { b };
    cos = cos.abs().min(1.0);
    let (p, q) = if cos > 0.9995 {
        (1.0 - k, k)
    } else {
        let t = cos.acos();
        (((1.0 - k) * t).sin() / t.sin(), (k * t).sin() / t.sin())
    };
    unitario(std::array::from_fn(|i| a[i] * p + b[i] * q))
}

pub(super) fn escalar(a: V3, k: f32) -> V3 {
    a.map(|x| x * k)
}

pub(super) fn tamanho(a: V3) -> f32 {
    a.iter().map(|x| x * x).sum::<f32>().sqrt()
}

pub(super) fn produto(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// A rotação que leva X, Y e Z a estes três eixos, perpendiculares e de tamanho 1.
pub(super) fn da_base(x: V3, y: V3, z: V3) -> Q4 {
    let (dx, dy, dz) = (x[0], y[1], z[2]);
    // pelo maior dos quatro, para nunca dividir por quase zero
    let q = if dx + dy + dz > 0.0 {
        [y[2] - z[1], z[0] - x[2], x[1] - y[0], 1.0 + dx + dy + dz]
    } else if dx >= dy && dx >= dz {
        [1.0 + dx - dy - dz, y[0] + x[1], z[0] + x[2], y[2] - z[1]]
    } else if dy >= dz {
        [y[0] + x[1], 1.0 + dy - dx - dz, z[1] + y[2], z[0] - x[2]]
    } else {
        [z[0] + x[2], z[1] + y[2], 1.0 + dz - dx - dy, x[1] - y[0]]
    };
    unitario(q)
}

fn matriz(q: Q4) -> M3 {
    let [x, y, z, w] = q;
    [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - z * w), 2.0 * (x * z + y * w)],
        [2.0 * (x * y + z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - x * w)],
        [2.0 * (x * z - y * w), 2.0 * (y * z + x * w), 1.0 - 2.0 * (x * x + y * y)],
    ]
}

/// Os ângulos Z, X, Y (em graus) de R = Rz · Rx · Ry, a ordem mais comum no BVH.
pub(super) fn zxy(q: Q4) -> V3 {
    let m = matriz(q);
    let x = m[2][1].clamp(-1.0, 1.0).asin();
    let (z, y) = if x.abs() < FRAC_PI_2 - 1e-3 {
        ((-m[0][1]).atan2(m[1][1]), (-m[2][0]).atan2(m[2][2]))
    } else {
        // no polo só a soma dos dois conta: tudo fica no Z
        (m[1][0].atan2(m[0][0]), 0.0)
    };
    [z, x, y].map(f32::to_degrees)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Quadro {
    /// a rotação de cada junta em relação ao pai
    pub giros: Vec<Q4>,
    pub quadril: V3,
}

#[derive(Clone, Debug)]
pub struct Animacao {
    pub nomes: Vec<String>,
    /// o pai vem sempre antes; −1 na raiz, que é a primeira
    pub pais: Vec<i32>,
    pub giros0: Vec<Q4>,
    pub posicoes0: Vec<V3>,
    pub quadros: Vec<Quadro>,
    pub fps: f32,
}

struct Leitor<'a>(&'a [u8]);

impl<'a> Leitor<'a> {
    fn pegar(&mut self, n: usize) -> Option<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n)?;
        self.0 = b;
        Some(a)
    }
    fn u32(&mut self) -> Option<usize> {
        usize::try_from(u32::from_le_bytes(self.pegar(4)?.try_into().ok()?)).ok()
    }
    fn vetores<const N: usize>(&mut self, n: usize) -> Option<Vec<[f32; N]>> {
        let v = super::extrair::floats(self.pegar(n.checked_mul(N * 4)?)?);
        // um número que não é número estragaria o arquivo inteiro sem aviso
        v.iter().all(|x| x.is_finite()).then(|| v.as_chunks::<N>().0.to_vec())
    }
}

impl Animacao {
    /// O arquivo de `movimento animar`. `None` = cortado ou estranho.
    pub fn ler(b: &[u8]) -> Option<Self> {
        let mut l = Leitor(b);
        if l.pegar(8)? != b"MOVIM01\0" {
            return None;
        }
        let (n, j) = (l.u32()?, l.u32()?);
        if n == 0 || !(1..=512).contains(&j) {
            return None;
        }
        let pais: Vec<i32> = l.pegar(j * 4)?.as_chunks::<4>().0.iter().map(|b| i32::from_le_bytes(*b)).collect();
        if pais.iter().enumerate().any(|(i, p)| if i == 0 { *p != -1 } else { !(0..i as i32).contains(p) }) {
            return None;
        }
        let nomes = (0..j)
            .map(|_| {
                let t = l.u32()?;
                Some(String::from_utf8_lossy(l.pegar(t)?).into_owned())
            })
            .collect::<Option<_>>()?;
        let giros0 = l.vetores::<4>(j)?.into_iter().map(unitario).collect();
        let posicoes0 = l.vetores(j)?;
        let quadros = (0..n)
            .map(|_| Some(Quadro { giros: l.vetores::<4>(j)?.into_iter().map(unitario).collect(), quadril: l.vetores::<3>(1)?[0] }))
            .collect::<Option<_>>()?;
        Some(Self { nomes, pais, giros0, posicoes0, quadros, fps: FPS_ENTRADA })
    }

    /// Onde fica cada junta, e para onde está virada.
    pub(super) fn mundo(&self, giros: &[Q4], quadril: V3) -> Vec<(V3, Q4)> {
        let mut v: Vec<(V3, Q4)> = Vec::with_capacity(giros.len());
        for (i, g) in giros.iter().enumerate() {
            v.push(match usize::try_from(self.pais[i]) {
                Ok(p) => (soma(v[p].0, girar(v[p].1, self.posicoes0[i])), unitario(vezes(v[p].1, *g))),
                Err(_) => (quadril, *g),
            });
        }
        v
    }

    fn mais_baixo(&self, giros: &[Q4], quadril: V3) -> f32 {
        self.mundo(giros, quadril).iter().map(|(p, _)| p[1]).fold(f32::INFINITY, f32::min)
    }

    pub fn preparar(&mut self, fps: u32, no_lugar: bool, repetir: bool) {
        self.reamostrar(fps as f32);
        self.aterrar();
        self.virar_para_a_frente();
        if no_lugar {
            self.parar_no_lugar();
        }
        if repetir {
            self.emendar();
        }
    }

    fn reamostrar(&mut self, fps: f32) {
        if fps != self.fps && self.quadros.len() > 1 {
            let ultimo = self.quadros.len() - 1;
            let saem = (ultimo as f32 / self.fps * fps).round().max(1.0) as usize;
            self.quadros = (0..=saem)
                .map(|i| {
                    let t = (i as f32 * self.fps / fps).min(ultimo as f32);
                    let a = (t as usize).min(ultimo - 1);
                    entre(&self.quadros[a], &self.quadros[a + 1], t - a as f32)
                })
                .collect();
        }
        self.fps = fps;
    }

    /// Em pé, na pose de descanso, o ponto mais baixo fica em zero. Na animação também: pelo quadro que quase é o mais baixo de
    /// todos, para um erro num quadro só não levantar o resto.
    fn aterrar(&mut self) {
        self.posicoes0[0] = [0.0; 3];
        self.posicoes0[0][1] = -self.mais_baixo(&self.giros0, [0.0; 3]);
        let mut baixos: Vec<f32> = self.quadros.iter().map(|q| self.mais_baixo(&q.giros, q.quadril)).collect();
        baixos.sort_by(f32::total_cmp);
        let chao = baixos[baixos.len() / 50];
        self.quadros.iter_mut().for_each(|q| q.quadril[1] -= chao);
    }

    /// No primeiro quadro a pessoa fica no centro, de frente para +Z, venha de onde vier no vídeo.
    fn virar_para_a_frente(&mut self) {
        let (Some(e), Some(d)) = (self.junta("LeftLeg"), self.junta("RightLeg")) else { return };
        let q0 = self.quadros[0].clone();
        let m = self.mundo(&q0.giros, q0.quadril);
        let esquerda = menos(m[e].0, m[d].0);
        // esquerda × cima = frente
        let angulo = -(-esquerda[2]).atan2(esquerda[0]);
        let volta: Q4 = [0.0, (angulo / 2.0).sin(), 0.0, (angulo / 2.0).cos()];
        let centro = [q0.quadril[0], 0.0, q0.quadril[2]];
        for q in &mut self.quadros {
            q.quadril = girar(volta, menos(q.quadril, centro));
            q.giros[0] = unitario(vezes(volta, q.giros[0]));
        }
    }

    fn junta(&self, nome: &str) -> Option<usize> {
        self.nomes.iter().position(|n| n == nome)
    }

    /// Tira o caminho e deixa o balanço do quadril: desconta a média de um segundo em volta.
    fn parar_no_lugar(&mut self) {
        let meia = (self.fps / 2.0).round().max(1.0) as usize;
        let antes: Vec<V3> = self.quadros.iter().map(|q| q.quadril).collect();
        let ultimo = antes.len() - 1;
        for (i, q) in self.quadros.iter_mut().enumerate() {
            // a janela encolhe por igual dos dois lados: nas pontas, meia janela puxaria para um lado
            let r = meia.min(i).min(ultimo - i);
            let j = &antes[i - r..=i + r];
            for e in [0, 2] {
                q.quadril[e] -= j.iter().map(|p| p[e]).sum::<f32>() / j.len() as f32;
            }
        }
    }

    /// O fim entra no começo aos poucos (até meio segundo), e o último quadro é igual ao primeiro: quem repete não vê a emenda.
    /// Com deslocamento, só o caminho andado continua no último.
    fn emendar(&mut self) {
        let n = self.quadros.len();
        let k = ((self.fps / 2.0).round() as usize).min(n / 4);
        if k == 0 {
            return;
        }
        let corpo = n - k;
        let andou = menos(self.quadros[corpo].quadril, self.quadros[0].quadril);
        let (inicio, fim) = self.quadros.split_at_mut(corpo);
        for (i, (a, b)) in inicio.iter_mut().zip(&*fim).enumerate() {
            let mut b = b.clone();
            b.quadril = [b.quadril[0] - andou[0], b.quadril[1], b.quadril[2] - andou[2]];
            *a = entre(&b, a, i as f32 / k as f32);
        }
        let mut ultimo = self.quadros[0].clone();
        ultimo.quadril = [ultimo.quadril[0] + andou[0], ultimo.quadril[1], ultimo.quadril[2] + andou[2]];
        self.quadros.truncate(corpo);
        self.quadros.push(ultimo);
    }

    // ─── os arquivos ─────────────────────────────────────────────────────────────────────────────

    /// Só o esqueleto e uma animação, sem malha: o Blender e o three.js leem assim.
    pub fn glb(&self, nome: &str, repetir: bool) -> Vec<u8> {
        let mut b = Vec::<u8>::new();
        let (mut vistas, mut leituras) = (Vec::new(), Vec::new());
        let mut por = |dados: Vec<f32>, tipo: &str, quantos: usize, limites: Option<(f32, f32)>| {
            let mut l = json!({ "bufferView": vistas.len(), "componentType": 5126, "count": quantos, "type": tipo });
            if let Some((min, max)) = limites {
                (l["min"], l["max"]) = (json!([min]), json!([max]));
            }
            vistas.push(json!({ "buffer": 0, "byteOffset": b.len(), "byteLength": dados.len() * 4 }));
            b.extend(dados.iter().flat_map(|x| x.to_le_bytes()));
            leituras.push(l);
            leituras.len() - 1
        };
        let (j, n) = (self.nomes.len(), self.quadros.len());
        let descanso = self.mundo(&self.giros0, self.posicoes0[0]);
        let inversas = descanso
            .iter()
            .flat_map(|(p, q)| {
                // por colunas: a rotação ao contrário e a posição desfeita
                let (m, v) = (matriz(inverso(*q)), girar(inverso(*q), *p));
                [0, 1, 2].into_iter().flat_map(move |c| [m[0][c], m[1][c], m[2][c], 0.0]).chain([-v[0], -v[1], -v[2], 1.0])
            })
            .collect();
        let inversas = por(inversas, "MAT4", j, None);
        let tempos: Vec<f32> = (0..n).map(|i| i as f32 / self.fps).collect();
        let fim = tempos[n - 1];
        let tempos = por(tempos, "SCALAR", n, Some((0.0, fim)));
        let quadril = por(self.quadros.iter().flat_map(|q| q.quadril).collect(), "VEC3", n, None);
        let mut amostras = vec![json!({ "input": tempos, "output": quadril, "interpolation": "LINEAR" })];
        let mut canais = vec![json!({ "sampler": 0, "target": { "node": 0, "path": "translation" } })];
        for i in 0..j {
            let mut antes = self.giros0[i];
            let giros = self
                .quadros
                .iter()
                .flat_map(|q| {
                    // q e −q são a mesma rotação: sem trocar de lado no meio, quem interpola número a número também acerta
                    let g = q.giros[i];
                    antes = if (0..4).map(|k| g[k] * antes[k]).sum::<f32>() < 0.0 { g.map(|x| -x) } else { g };
                    antes
                })
                .collect();
            let saida = por(giros, "VEC4", n, None);
            canais.push(json!({ "sampler": amostras.len(), "target": { "node": i, "path": "rotation" } }));
            amostras.push(json!({ "input": tempos, "output": saida, "interpolation": "LINEAR" }));
        }
        let nos: Vec<_> = (0..j)
            .map(|i| {
                let filhos: Vec<usize> = (0..j).filter(|f| self.pais[*f] == i as i32).collect();
                let mut no = json!({ "name": self.nomes[i], "translation": self.posicoes0[i], "rotation": self.giros0[i] });
                if !filhos.is_empty() {
                    no["children"] = json!(filhos);
                }
                no
            })
            .collect();
        let doc = json!({
            "asset": { "version": "2.0", "generator": "Motor LLM" },
            "extras": { "repetir": repetir, "fps": self.fps },
            "scene": 0,
            "scenes": [{ "nodes": [0] }],
            "nodes": nos,
            "skins": [{ "name": "Esqueleto", "skeleton": 0, "joints": (0..j).collect::<Vec<_>>(), "inverseBindMatrices": inversas }],
            "animations": [{ "name": nome, "samplers": amostras, "channels": canais }],
            "accessors": leituras,
            "bufferViews": vistas,
            "buffers": [{ "byteLength": b.len() }],
        });
        let mut texto = doc.to_string().into_bytes();
        texto.resize(texto.len().next_multiple_of(4), b' ');
        let total = 12 + 8 + texto.len() + 8 + b.len();
        let mut s = Vec::with_capacity(total);
        s.extend(b"glTF");
        for x in [2, total, texto.len()] {
            s.extend((x as u32).to_le_bytes());
        }
        s.extend(b"JSON");
        s.extend(texto);
        s.extend((b.len() as u32).to_le_bytes());
        s.extend(b"BIN\0");
        s.extend(b);
        s
    }

    /// O BVH não guarda para onde cada osso está virado no descanso: os ossos vão alinhados ao mundo, e os giros são a diferença
    /// para o descanso. Em centímetros, como é costume.
    pub fn bvh(&self) -> String {
        use std::fmt::Write;
        const CM: f32 = 100.0;
        let descanso = self.mundo(&self.giros0, self.posicoes0[0]);
        let mut s = String::from("HIERARCHY\n");
        let mut ordem = Vec::new();
        self.ramo(0, 0, &descanso, &mut ordem, &mut s);
        let _ = write!(s, "MOTION\nFrames: {}\nFrame Time: {:.6}\n", self.quadros.len(), 1.0 / self.fps);
        for q in &self.quadros {
            let m = self.mundo(&q.giros, q.quadril);
            // quanto cada junta girou no mundo desde o descanso
            let girou: Vec<Q4> = m.iter().zip(&descanso).map(|((_, a), (_, b))| vezes(*a, inverso(*b))).collect();
            let _ = write!(s, "{:.4} {:.4} {:.4}", q.quadril[0] * CM, q.quadril[1] * CM, q.quadril[2] * CM);
            for &i in &ordem {
                let g = usize::try_from(self.pais[i]).map_or(girou[i], |p| vezes(inverso(girou[p]), girou[i]));
                let [z, x, y] = zxy(unitario(g));
                let _ = write!(s, " {z:.4} {x:.4} {y:.4}");
            }
            s.push('\n');
        }
        s
    }

    fn ramo(&self, i: usize, fundo: usize, descanso: &[(V3, Q4)], ordem: &mut Vec<usize>, s: &mut String) {
        use std::fmt::Write;
        const CM: f32 = 100.0;
        let t = "\t".repeat(fundo);
        ordem.push(i);
        let (tipo, d, canais) = match usize::try_from(self.pais[i]) {
            Ok(p) => ("JOINT", menos(descanso[i].0, descanso[p].0), "3"),
            Err(_) => ("ROOT", [0.0; 3], "6 Xposition Yposition Zposition"),
        };
        let _ = write!(
            s,
            "{t}{tipo} {}\n{t}{{\n{t}\tOFFSET {:.4} {:.4} {:.4}\n{t}\tCHANNELS {canais} Zrotation Xrotation Yrotation\n",
            self.nomes[i],
            d[0] * CM,
            d[1] * CM,
            d[2] * CM
        );
        let filhos: Vec<usize> = (0..self.pais.len()).filter(|f| self.pais[*f] == i as i32).collect();
        if filhos.is_empty() {
            let _ = write!(s, "{t}\tEnd Site\n{t}\t{{\n{t}\t\tOFFSET 0.0000 1.0000 0.0000\n{t}\t}}\n");
        }
        for f in filhos {
            self.ramo(f, fundo + 1, descanso, ordem, s);
        }
        let _ = writeln!(s, "{t}}}");
    }
}

fn entre(a: &Quadro, b: &Quadro, k: f32) -> Quadro {
    Quadro {
        giros: a.giros.iter().zip(&b.giros).map(|(a, b)| misturar(*a, *b, k)).collect(),
        quadril: std::array::from_fn(|i| a.quadril[i] + (b.quadril[i] - a.quadril[i]) * k),
    }
}
