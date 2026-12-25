//! Os 33 pontos do corpo em cada quadro, com o MediaPipe Pose Landmarker (BlazePose GHUM 3D, da Google, Apache-2.0): um detector
//! acha a pessoa, e daí em diante o próprio leitor de pontos diz onde ela estará no quadro seguinte.
//!
//! As medidas (âncoras, folga do recorte, faixas de cor) são as da configuração pública do MediaPipe.

use super::rede::{Rede, logistica};
use crate::midia::Quadro;
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::io::Read;

pub const PONTOS: usize = 33;
const DETECTOR: usize = 224;
const LEITOR: usize = 256;
const ANCORAS: usize = 2254;
/// Folga em volta do corpo no recorte.
const FOLGA: f32 = 1.25;
const NOTA_MINIMA: f32 = 0.5;

/// Um quadrado da imagem, em pontos dela, girado para a pessoa ficar em pé.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Recorte {
    pub centro: [f32; 2],
    pub lado: f32,
    pub giro: f32,
}

impl Recorte {
    /// Do meio do quadril e do ponto que marca o alto do corpo.
    pub(super) fn do_corpo(quadril: [f32; 2], alto: [f32; 2]) -> Self {
        let (dx, dy) = (alto[0] - quadril[0], alto[1] - quadril[1]);
        let giro = FRAC_PI_2 - (-dy).atan2(dx);
        Self { centro: quadril, lado: 2.0 * dx.hypot(dy) * FOLGA, giro: giro - TAU * ((giro + PI) / TAU).floor() }
    }

    /// Do quadrado (0 a 1) para a imagem.
    pub(super) fn para_a_imagem(&self, x: f32, y: f32) -> [f32; 2] {
        let (s, c) = self.giro.sin_cos();
        let (x, y) = ((x - 0.5) * self.lado, (y - 0.5) * self.lado);
        [self.centro[0] + x * c - y * s, self.centro[1] + x * s + y * c]
    }

    fn raio(&self) -> f32 {
        self.lado / (2.0 * FOLGA)
    }

    /// Quão longe do meio do corpo, em raios dele: até 1, o ponto está sobre a pessoa.
    fn distancia(&self, p: [f32; 2]) -> f32 {
        (p[0] - self.centro[0]).hypot(p[1] - self.centro[1]) / self.raio().max(1.0)
    }
}

/// O que se viu da pessoa num quadro.
#[derive(Clone, Debug, PartialEq)]
pub struct Observado {
    /// metros, a partir do meio do quadril: X para a direita da imagem, Y para baixo, Z para longe da câmera
    pub mundo: [[f32; 3]; PONTOS],
    /// em pontos da imagem
    pub imagem: [[f32; 2]; PONTOS],
    /// 0 a 1
    pub visivel: [f32; PONTOS],
}

pub struct Pose {
    detector: Rede,
    leitor: Rede,
    ancoras: Vec<[f32; 2]>,
}

/// O meio de cada caixa que o detector avalia: duas por casa em 28×28 e 14×14, e seis em 7×7.
pub(super) fn ancoras() -> Vec<[f32; 2]> {
    let mut v = Vec::with_capacity(ANCORAS);
    for (n, vezes) in [(28, 2), (14, 2), (7, 6)] {
        for y in 0..n {
            for x in 0..n {
                v.extend(std::iter::repeat_n([(x as f32 + 0.5) / n as f32, (y as f32 + 0.5) / n as f32], vezes));
            }
        }
    }
    v
}

/// O recorte em `n`×`n`, com a cor em `faixa`; fora da imagem é preto.
fn amostrar(q: &Quadro, r: &Recorte, n: usize, faixa: (f32, f32)) -> Vec<f32> {
    let (l, a) = (q.largura as i64, q.altura as i64);
    let k = (faixa.1 - faixa.0) / 255.0;
    let mut v = Vec::with_capacity(n * n * 3);
    for y in 0..n {
        for x in 0..n {
            let [px, py] = r.para_a_imagem((x as f32 + 0.5) / n as f32, (y as f32 + 0.5) / n as f32);
            let (px, py) = (px - 0.5, py - 0.5);
            let (x0, y0) = (px.floor(), py.floor());
            let (kx, ky) = (px - x0, py - y0);
            let (x0, y0) = (x0 as i64, y0 as i64);
            let mut cor = [0.0f32; 3];
            for (dx, dy, w) in [(0, 0, (1.0 - kx) * (1.0 - ky)), (1, 0, kx * (1.0 - ky)), (0, 1, (1.0 - kx) * ky), (1, 1, kx * ky)] {
                let (x, y) = (x0 + dx, y0 + dy);
                if (0..l).contains(&x) && (0..a).contains(&y) {
                    let i = ((y * l + x) * 3) as usize;
                    cor.iter_mut().zip(&q.rgb[i..i + 3]).for_each(|(c, b)| *c += w * f32::from(*b));
                }
            }
            v.extend(cor.map(|c| faixa.0 + c * k));
        }
    }
    v
}

impl Pose {
    /// Do pacote `.task`, que é um zip com as duas redes.
    pub fn abrir(pacote: &[u8]) -> Result<Self, String> {
        let ruim = |e: &dyn std::fmt::Display| format!("o modelo de pontos do corpo não abre: {e}");
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(pacote)).map_err(|e| ruim(&e))?;
        let mut ler = |nome: &str, saidas: &[&str]| {
            let mut b = Vec::new();
            z.by_name(nome).map_err(|e| ruim(&e))?.take(256 << 20).read_to_end(&mut b).map_err(|e| ruim(&e))?;
            Rede::ler(&b, saidas)
        };
        Ok(Self {
            detector: ler("pose_detector.tflite", &["Identity", "Identity_1"])?,
            // sem o recorte da silhueta (Identity_2) e o mapa de calor (Identity_3)
            leitor: ler("pose_landmarks_detector.tflite", &["Identity", "Identity_1", "Identity_4"])?,
            ancoras: ancoras(),
        })
    }

    /// As pessoas dentro de uma parte quadrada da imagem, da nota maior para a menor.
    fn detectar(&self, q: &Quadro, janela: &Recorte) -> Vec<Recorte> {
        let s = self.detector.rodar(amostrar(q, janela, DETECTOR, (-1.0, 1.0)));
        let mut achadas: Vec<(f32, Recorte)> = s[1]
            .iter()
            .zip(s[0].as_chunks::<12>().0)
            .zip(&self.ancoras)
            .map(|((nota, c), a)| (logistica(nota.clamp(-100.0, 100.0)), c, a))
            .filter(|(nota, ..)| *nota >= NOTA_MINIMA)
            .map(|(nota, c, a)| {
                // depois da caixa (4 números) vêm quatro pontos: o quadril e o alto do corpo são os dois primeiros
                let ponto = |i: usize| janela.para_a_imagem(c[4 + 2 * i] / DETECTOR as f32 + a[0], c[5 + 2 * i] / DETECTOR as f32 + a[1]);
                (nota, Recorte::do_corpo(ponto(0), ponto(1)))
            })
            .filter(|(_, r)| r.lado.is_finite() && r.lado > 8.0)
            .collect();
        achadas.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut v: Vec<Recorte> = Vec::new();
        for (_, r) in achadas {
            // a mesma pessoa é achada por várias âncoras vizinhas
            if v.iter().all(|x| x.distancia(r.centro) > 0.35) {
                v.push(r);
            }
        }
        v
    }

    /// Quem seguir. `ponto`, em pontos da imagem: sobre a pessoa; sem ele, a maior.
    pub fn escolher(&self, q: &Quadro, ponto: Option<[f32; 2]>) -> Option<Recorte> {
        let (l, a) = (q.largura as f32, q.altura as f32);
        let inteira = Recorte { centro: [l / 2.0, a / 2.0], lado: l.max(a), giro: 0.0 };
        let Some(p) = ponto else {
            return self.detectar(q, &inteira).into_iter().max_by(|a, b| a.lado.total_cmp(&b.lado));
        };
        // uma pessoa pequena some na imagem reduzida: chega mais perto do ponto marcado
        [1.0, 0.6, 0.35].into_iter().find_map(|k| {
            let janela = if k == 1.0 { inteira } else { Recorte { centro: p, lado: inteira.lado * k, giro: 0.0 } };
            self.detectar(q, &janela).into_iter().filter(|r| r.distancia(p) <= 1.0).min_by(|a, b| a.distancia(p).total_cmp(&b.distancia(p)))
        })
    }

    /// A pessoa que se perdeu, se voltou perto de onde estava e com tamanho parecido.
    fn reachar(&self, q: &Quadro, antes: &Recorte, faz: u32) -> Option<Recorte> {
        let alcance = 0.8 + 0.1 * faz as f32;
        let (l, a) = (q.largura as f32, q.altura as f32);
        self.detectar(q, &Recorte { centro: [l / 2.0, a / 2.0], lado: l.max(a), giro: 0.0 })
            .into_iter()
            .filter(|r| antes.distancia(r.centro) <= alcance.min(3.0) && (0.5..=2.0).contains(&(r.lado / antes.lado)))
            .min_by(|a, b| antes.distancia(a.centro).total_cmp(&antes.distancia(b.centro)))
    }

    /// Os pontos dentro do recorte, e o recorte para o quadro seguinte.
    fn ler(&self, q: &Quadro, r: &Recorte) -> Option<(Observado, Recorte)> {
        let s = self.leitor.rodar(amostrar(q, r, LEITOR, (0.0, 1.0)));
        interpretar(&s[0], *s[1].first()?, &s[2], r)
    }

    /// Um quadro. `onde` é atualizado; `sumida` conta há quantos quadros a pessoa não é vista.
    pub fn acompanhar(&self, q: &Quadro, onde: &mut Recorte, sumida: &mut u32) -> Option<Observado> {
        let visto = if *sumida == 0 { self.ler(q, onde) } else { None };
        let visto = visto.or_else(|| self.reachar(q, onde, *sumida).and_then(|r| self.ler(q, &r)));
        match visto {
            Some((o, r)) => {
                (*onde, *sumida) = (r, 0);
                Some(o)
            }
            None => {
                *sumida += 1;
                None
            }
        }
    }
}

/// `tela`: 39 pontos de cinco números (x, y, z, visível, presente); `mundo`: os mesmos, em metros. Os dois depois dos 33 marcam
/// o meio do quadril e o alto do corpo, para o quadro seguinte. `None` = não há ninguém ali.
pub(super) fn interpretar(tela: &[f32], presente: f32, mundo: &[f32], r: &Recorte) -> Option<(Observado, Recorte)> {
    if !(NOTA_MINIMA..=1.0).contains(&presente) || tela.len() < 35 * 5 || mundo.len() < PONTOS * 3 || tela.iter().chain(mundo).any(|x| !x.is_finite()) {
        return None;
    }
    let ponto = |i: usize| r.para_a_imagem(tela[i * 5] / LEITOR as f32, tela[i * 5 + 1] / LEITOR as f32);
    let (s, c) = r.giro.sin_cos();
    let o = Observado {
        mundo: std::array::from_fn(|i| {
            let [x, y, z] = [mundo[i * 3], mundo[i * 3 + 1], mundo[i * 3 + 2]];
            [x * c - y * s, x * s + y * c, z]
        }),
        imagem: std::array::from_fn(ponto),
        visivel: std::array::from_fn(|i| logistica(tela[i * 5 + 3]) * logistica(tela[i * 5 + 4])),
    };
    let proximo = Recorte::do_corpo(ponto(33), ponto(34));
    (proximo.lado > 8.0).then_some((o, proximo))
}
