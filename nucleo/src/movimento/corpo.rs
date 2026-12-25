//! Dos 33 pontos soltos de cada quadro para um esqueleto que gira: comprimentos fixos, um giro por osso, o caminho da pessoa e os
//! pés presos no chão. Os nomes das juntas são os do SOMA, o esqueleto do GEM-X, com menos juntas: a prévia e o `movimento.py`
//! não veem diferença.
//!
//! No descanso a pessoa está em T, de frente para +Z, com as palmas para baixo, e todas as juntas estão alinhadas ao mundo.

use super::esqueleto::{Animacao, Q4, Quadro, V3, da_base, escalar, girar, inverso, menos, misturar, produto, soma, tamanho, unitario, vezes};
use super::pose::{Observado, PONTOS};

const FPS: f32 = 30.0;

// os pontos do BlazePose; o da direita é o da esquerda + 1
const NARIZ: usize = 0;
const ORELHA: usize = 7;
const OMBRO: usize = 11;
const COTOVELO: usize = 13;
const PULSO: usize = 15;
const MINIMO: usize = 17;
const INDICADOR: usize = 19;
const QUADRIL: usize = 23;
const JOELHO: usize = 25;
const TORNOZELO: usize = 27;
const CALCANHAR: usize = 29;
const PONTA_DO_PE: usize = 31;
/// Os que dizem se a pessoa está bem à vista.
const PRINCIPAIS: [usize; 13] = [0, 11, 12, 13, 14, 15, 16, 23, 24, 25, 26, 27, 28];

const N: usize = 33;
const JUNTAS: [(&str, i32); N] = [
    ("Hips", -1),
    ("Spine1", 0),
    ("Spine2", 1),
    ("Chest", 2),
    ("Neck1", 3),
    ("Head", 4),
    ("HeadEnd", 5),
    ("LeftShoulder", 3),
    ("LeftArm", 7),
    ("LeftForeArm", 8),
    ("LeftHand", 9),
    ("LeftHandIndex1", 10),
    ("LeftHandMiddle1", 10),
    ("LeftHandPinky1", 10),
    ("RightShoulder", 3),
    ("RightArm", 14),
    ("RightForeArm", 15),
    ("RightHand", 16),
    ("RightHandIndex1", 17),
    ("RightHandMiddle1", 17),
    ("RightHandPinky1", 17),
    ("LeftLeg", 0),
    ("LeftShin", 21),
    ("LeftFoot", 22),
    ("LeftToeBase", 23),
    ("LeftToeEnd", 24),
    ("RightLeg", 0),
    ("RightShin", 26),
    ("RightFoot", 27),
    ("RightToeBase", 28),
    ("RightToeEnd", 29),
    // o fim da mão, para quem lê o esqueleto saber o comprimento dela
    ("LeftHandMiddleEnd", 12),
    ("RightHandMiddleEnd", 19),
];
/// Onde começa cada braço e cada perna, da esquerda e da direita.
const BRACO: [usize; 2] = [8, 15];
const PERNA: [usize; 2] = [21, 26];

type Pontos = [V3; PONTOS];

struct Instante {
    /// metros, a partir do meio do quadril; X para a esquerda da pessoa de frente, Y para cima, Z para a câmera
    mundo: Pontos,
    /// na imagem, com o Y para cima
    imagem: [[f32; 2]; PONTOS],
    visivel: [f32; PONTOS],
}

fn meio(a: V3, b: V3) -> V3 {
    escalar(soma(a, b), 0.5)
}

fn ponto(a: V3, b: V3) -> f32 {
    (0..3).map(|i| a[i] * b[i]).sum()
}

fn norma(v: V3) -> Option<V3> {
    let n = tamanho(v);
    (n > 1e-5).then(|| escalar(v, 1.0 / n))
}

/// `v` sem a parte que segue `eixo` (de tamanho 1).
fn atravessado(v: V3, eixo: V3) -> Option<V3> {
    norma(menos(v, escalar(eixo, ponto(v, eixo))))
}

/// Média com pesos de sino em volta de cada quadro: sem atraso, porque o futuro já é conhecido.
pub(super) fn suavizar<T>(v: &[T], sigma: f32, mut somar: impl FnMut(&[(f32, &T)]) -> T) -> Vec<T> {
    let raio = (sigma * 3.0).ceil() as usize;
    (0..v.len())
        .map(|i| {
            let faixa = i.saturating_sub(raio)..(i + raio + 1).min(v.len());
            let mut pesos: Vec<(f32, &T)> = faixa.map(|k| ((-0.5 * ((k as f32 - i as f32) / sigma.max(1e-3)).powi(2)).exp(), &v[k])).collect();
            let total: f32 = pesos.iter().map(|p| p.0).sum();
            pesos.iter_mut().for_each(|p| p.0 /= total);
            somar(&pesos)
        })
        .collect()
}

fn suavizar_numeros<const D: usize>(v: &[[f32; D]], sigma: f32) -> Vec<[f32; D]> {
    suavizar(v, sigma, |p| std::array::from_fn(|i| p.iter().map(|(w, x)| w * x[i]).sum()))
}

/// Onde a pessoa não foi vista, em linha reta entre a última e a próxima vez.
fn preencher(v: &[Option<Observado>]) -> Option<Vec<Instante>> {
    let vistos: Vec<(usize, &Observado)> = v.iter().enumerate().filter_map(|(i, o)| Some((i, o.as_ref()?))).collect();
    let primeiro = vistos.first()?;
    Some(
        (0..v.len())
            .map(|i| {
                let p = vistos.partition_point(|(k, _)| *k <= i);
                let a = if p == 0 { primeiro } else { &vistos[p - 1] };
                let b = vistos.get(p).unwrap_or(a);
                let k = if b.0 > a.0 { (i.saturating_sub(a.0)) as f32 / (b.0 - a.0) as f32 } else { 0.0 };
                let m = |a: f32, b: f32| a + (b - a) * k;
                Instante {
                    mundo: std::array::from_fn(|j| {
                        let (a, b) = (a.1.mundo[j], b.1.mundo[j]);
                        [m(a[0], b[0]), -m(a[1], b[1]), -m(a[2], b[2])]
                    }),
                    imagem: std::array::from_fn(|j| [m(a.1.imagem[j][0], b.1.imagem[j][0]), -m(a.1.imagem[j][1], b.1.imagem[j][1])]),
                    visivel: std::array::from_fn(|j| m(a.1.visivel[j], b.1.visivel[j])),
                }
            })
            .collect(),
    )
}

fn mediana(mut v: Vec<f32>) -> f32 {
    v.sort_by(f32::total_cmp);
    v.get(v.len() / 2).copied().unwrap_or(0.0)
}

/// O comprimento mais comum entre dois pontos, dos dois lados do corpo; de preferência onde os dois estão à vista.
fn comprimento(v: &[Instante], a: usize, b: usize, entre: std::ops::RangeInclusive<f32>) -> f32 {
    let de = |minimo: f32| -> Vec<f32> {
        v.iter()
            .flat_map(|t| (0..2).map(move |lado| (t, a + lado, b + lado)))
            .filter(|(t, a, b)| t.visivel[*a].min(t.visivel[*b]) >= minimo)
            .map(|(t, a, b)| tamanho(menos(t.mundo[b], t.mundo[a])))
            .collect()
    };
    let bons = de(0.5);
    mediana(if bons.len() >= 10 { bons } else { de(0.0) }).clamp(*entre.start(), *entre.end())
}

/// As posições locais no descanso, com as medidas desta pessoa.
fn descanso(v: &[Instante]) -> [V3; N] {
    let largura = |a: usize| mediana(v.iter().map(|t| tamanho(menos(t.mundo[a], t.mundo[a + 1]))).collect()) / 2.0;
    let (quadril, ombro) = (largura(QUADRIL).clamp(0.06, 0.2), largura(OMBRO).clamp(0.1, 0.3));
    let entre = |a: usize, b: usize| {
        mediana(v.iter().map(|t| tamanho(menos(meio(t.mundo[a], t.mundo[a + 1]), meio(t.mundo[b], t.mundo[b + 1])))).collect())
    };
    let tronco = entre(OMBRO, QUADRIL).clamp(0.25, 0.8);
    let cabeca = entre(ORELHA, OMBRO).clamp(0.1, 0.35);
    let (braco, antebraco) = (comprimento(v, OMBRO, COTOVELO, 0.12..=0.5), comprimento(v, COTOVELO, PULSO, 0.1..=0.45));
    let mao = comprimento(v, PULSO, INDICADOR, 0.05..=0.14);
    let (coxa, canela) = (comprimento(v, QUADRIL, JOELHO, 0.2..=0.7), comprimento(v, JOELHO, TORNOZELO, 0.2..=0.7));
    let pe = comprimento(v, CALCANHAR, PONTA_DO_PE, 0.12..=0.35);
    let tornozelo = comprimento(v, TORNOZELO, CALCANHAR, 0.04..=0.12);
    let mut p = [[0.0; 3]; N];
    p[1] = [0.0, tronco * 0.2, 0.0];
    p[2] = [0.0, tronco * 0.25, 0.0];
    p[3] = [0.0, tronco * 0.25, 0.0];
    p[4] = [0.0, tronco * 0.35, 0.0];
    p[5] = [0.0, cabeca * 0.6, 0.0];
    p[6] = [0.0, 0.18, 0.0];
    for (lado, x) in [(0, 1.0), (1, -1.0)] {
        let b = BRACO[lado];
        p[b - 1] = [x * ombro * 0.2, tronco * 0.28, 0.0];
        p[b] = [x * ombro * 0.8, tronco * 0.02, 0.0];
        p[b + 1] = [x * braco, 0.0, 0.0];
        p[b + 2] = [x * antebraco, 0.0, 0.0];
        p[b + 3] = [x * mao, 0.0, 0.03];
        p[b + 4] = [x * mao, 0.0, 0.01];
        p[b + 5] = [x * mao * 0.9, 0.0, -0.04];
        p[31 + lado] = [x * 0.08, 0.0, 0.0];
        let c = PERNA[lado];
        p[c] = [x * quadril, 0.0, 0.0];
        p[c + 1] = [0.0, -coxa, 0.0];
        p[c + 2] = [0.0, -canela, 0.0];
        // o calcanhar fica atrás do tornozelo: o que sobra do pé vai para a frente
        p[c + 3] = [0.0, -tornozelo, pe * 0.55];
        p[c + 4] = [0.0, 0.0, pe * 0.25];
    }
    p
}

/// A menor rotação que leva `a` a `b`, os dois de tamanho 1.
fn arco(a: V3, b: V3) -> Q4 {
    let c = produto(a, b);
    let w = 1.0 + ponto(a, b);
    if w < 1e-4 {
        // opostos: meia-volta em torno de qualquer eixo atravessado
        let e = atravessado([0.0, 1.0, 0.0], a).or_else(|| atravessado([1.0, 0.0, 0.0], a)).unwrap_or([0.0, 0.0, 1.0]);
        return [e[0], e[1], e[2], 0.0];
    }
    unitario([c[0], c[1], c[2], w])
}

/// O eixo em que o cotovelo ou o joelho dobra. Com o membro quase esticado os três pontos não dizem qual é: aí vale `outro`.
fn dobra(d1: V3, d2: V3, outro: V3) -> V3 {
    let c = produto(d1, d2);
    let k = ((tamanho(c) - 0.12) / 0.3).clamp(0.0, 1.0);
    let k = k * k * (3.0 - 2.0 * k);
    let medido = norma(c).unwrap_or(outro);
    norma(soma(escalar(medido, k), escalar(outro, 1.0 - k))).unwrap_or(outro)
}

/// O giro de um osso que no descanso segue `eixo0` e dobra em torno de `dobra0`, atravessados.
fn do_osso(eixo0: V3, dobra0: V3, eixo: V3, dobra: V3) -> Option<Q4> {
    let d = atravessado(dobra, eixo)?;
    // as duas bases, uma levada à outra
    let (a, b) = (da_base(eixo0, dobra0, produto(eixo0, dobra0)), da_base(eixo, d, produto(eixo, d)));
    Some(unitario(vezes(b, inverso(a))))
}

/// O giro de cada junta no mundo. Um osso sem direção (dois pontos no mesmo lugar) segue o pai.
fn giros_do_mundo(m: &Pontos) -> [Q4; N] {
    let parado = [0.0, 0.0, 0.0, 1.0];
    let mut g: [Option<Q4>; N] = [None; N];
    let (qm, om) = (meio(m[QUADRIL], m[QUADRIL + 1]), meio(m[OMBRO], m[OMBRO + 1]));
    let cima = norma(menos(om, qm)).unwrap_or([0.0, 1.0, 0.0]);
    let tronco = |a: usize| atravessado(menos(m[a], m[a + 1]), cima).map(|x| da_base(x, cima, produto(x, cima)));
    let peito = tronco(OMBRO).or_else(|| tronco(QUADRIL)).unwrap_or(parado);
    let quadril = tronco(QUADRIL).unwrap_or(peito);
    g[0] = Some(quadril);
    g[1] = Some(misturar(quadril, peito, 1.0 / 3.0));
    g[2] = Some(misturar(quadril, peito, 2.0 / 3.0));
    g[3] = Some(peito);
    // a cabeça: de uma orelha à outra, e das orelhas ao nariz, que olhando para a frente fica uns 12° abaixo delas
    let orelhas = meio(m[ORELHA], m[ORELHA + 1]);
    let cabeca = norma(menos(m[ORELHA], m[ORELHA + 1])).and_then(|x| {
        let f = atravessado(menos(m[NARIZ], orelhas), x)?;
        let olhar = da_base(x, produto(f, x), f);
        Some(vezes(olhar, [-(6f32.to_radians().sin()), 0.0, 0.0, 6f32.to_radians().cos()]))
    });
    let cabeca = cabeca.unwrap_or(peito);
    g[4] = Some(misturar(peito, cabeca, 0.5));
    g[5] = Some(cabeca);
    for (lado, x) in [(0, 1.0), (1, -1.0)] {
        // ── braço: em T, com a palma para baixo, o cotovelo dobra para a frente ──
        let b = BRACO[lado];
        let (eixo0, dobra0) = ([x, 0.0, 0.0], [0.0, -x, 0.0]);
        let (o, c, p) = (m[OMBRO + lado], m[COTOVELO + lado], m[PULSO + lado]);
        let d1 = norma(menos(c, o)).unwrap_or(girar(peito, eixo0));
        let d2 = norma(menos(p, c)).unwrap_or(d1);
        let solta = vezes(arco(girar(peito, eixo0), d1), peito);
        let eixo = dobra(d1, d2, girar(solta, dobra0));
        g[b] = do_osso(eixo0, dobra0, d1, eixo).or(Some(solta));
        // a mão: do pulso aos nós dos dedos, e do mínimo ao indicador
        let (ind, min) = (m[INDICADOR + lado], m[MINIMO + lado]);
        let dm = norma(menos(meio(ind, min), p)).unwrap_or(d2);
        // no descanso: o indicador para +Z e a mão para `eixo0`; o eixo da dobra é mão × indicador
        let da_mao = norma(produto(dm, menos(ind, min))).unwrap_or(eixo);
        // o antebraço divide a torção entre o cotovelo e a mão
        let meia = if ponto(da_mao, eixo) > -0.5 { soma(da_mao, eixo) } else { eixo };
        g[b + 1] = do_osso(eixo0, dobra0, d2, meia).or_else(|| do_osso(eixo0, dobra0, d2, eixo));
        g[b + 2] = do_osso(eixo0, dobra0, dm, da_mao).or(g[b + 1]);

        // ── perna: o joelho dobra para trás, em torno do eixo que vai para a esquerda ──
        let k = PERNA[lado];
        let (q, j, t) = (m[QUADRIL + lado], m[JOELHO + lado], m[TORNOZELO + lado]);
        let baixo = [0.0, -1.0, 0.0];
        let d1 = norma(menos(j, q)).unwrap_or(girar(quadril, baixo));
        let d2 = norma(menos(t, j)).unwrap_or(d1);
        let frente = norma(menos(m[PONTA_DO_PE + lado], m[CALCANHAR + lado]));
        // com a perna esticada, o joelho aponta para onde o pé aponta
        let do_pe = frente.and_then(|f| norma(produto(escalar(d1, -1.0), f))).unwrap_or(girar(quadril, [1.0, 0.0, 0.0]));
        let eixo = dobra(d1, d2, do_pe);
        let lateral0 = [1.0, 0.0, 0.0];
        g[k] = do_osso(baixo, lateral0, d1, eixo);
        g[k + 1] = do_osso(baixo, lateral0, d2, eixo).or(g[k]);
        g[k + 2] = frente.and_then(|f| do_osso([0.0, 0.0, 1.0], lateral0, f, eixo)).or(g[k + 1]);
    }
    let mut s = [parado; N];
    for (i, (_, pai)) in JUNTAS.iter().enumerate() {
        s[i] = g[i].unwrap_or(if *pai >= 0 { s[*pai as usize] } else { parado });
    }
    s
}

/// Quantos pontos da imagem valem um metro, e onde cai o meio do quadril.
fn enquadrar(t: &Instante) -> ([f32; 2], f32) {
    let quais = [OMBRO, OMBRO + 1, QUADRIL, QUADRIL + 1, JOELHO, JOELHO + 1, TORNOZELO, TORNOZELO + 1];
    let w = |i: usize| t.visivel[i].powi(2) + 1e-3;
    let total: f32 = quais.iter().map(|i| w(*i)).sum();
    let media = |f: &dyn Fn(usize) -> f32| quais.iter().map(|i| w(*i) * f(*i)).sum::<f32>() / total;
    let (mx, my) = (media(&|i| t.mundo[i][0]), media(&|i| t.mundo[i][1]));
    let (ix, iy) = (media(&|i| t.imagem[i][0]), media(&|i| t.imagem[i][1]));
    let junto = media(&|i| (t.mundo[i][0] - mx) * (t.imagem[i][0] - ix) + (t.mundo[i][1] - my) * (t.imagem[i][1] - iy));
    let so = media(&|i| (t.mundo[i][0] - mx).powi(2) + (t.mundo[i][1] - my).powi(2));
    let escala = (junto / so.max(1e-4)).max(1.0);
    ([ix - escala * mx, iy - escala * my], escala)
}

/// O caminho do quadril em metros, visto pela câmera parada. A distância sai do tamanho da pessoa na imagem: é o menos certo.
fn caminho(v: &[Instante], largura: f32, altura: f32, sigma: f32) -> Vec<V3> {
    // sem saber a lente, a mais comum em celular: o foco do tamanho do lado maior
    let foco = largura.max(altura);
    let (centros, escalas): (Vec<[f32; 2]>, Vec<[f32; 1]>) = v.iter().map(enquadrar).map(|(c, e)| (c, [e.ln()])).unzip();
    let escalas = suavizar_numeros(&escalas, 9.0);
    let p: Vec<V3> = centros
        .iter()
        .zip(&escalas)
        .map(|(c, e)| {
            let e = e[0].exp();
            [(c[0] - largura / 2.0) / e, (c[1] + altura / 2.0) / e, -foco / e]
        })
        .collect();
    suavizar_numeros(&p, sigma)
}

/// Os trechos em que um pé está no chão: baixo e quase parado.
pub(super) fn apoios(pe: &[V3], baixo: &[f32], chao: &[f32]) -> Vec<(usize, usize)> {
    let n = pe.len();
    let mut toca: Vec<bool> = (0..n)
        .map(|i| {
            let (a, b) = (i.saturating_sub(1), (i + 1).min(n - 1));
            let d = menos(pe[b], pe[a]);
            let rapidez = d[0].hypot(d[2]) * FPS / (b - a).max(1) as f32;
            baixo[i] - chao[i] < 0.07 && rapidez < 0.5
        })
        .collect();
    let trechos = |v: &[bool], qual: bool| -> Vec<(usize, usize)> {
        let mut t = Vec::new();
        let mut i = 0;
        for g in v.chunk_by(|a, b| a == b) {
            if g[0] == qual {
                t.push((i, i + g.len() - 1));
            }
            i += g.len();
        }
        t
    };
    // uma falha de um ou dois quadros no meio do apoio é tremor
    for (a, b) in trechos(&toca, false) {
        if a > 0 && b + 1 < n && b - a < 2 {
            toca[a..=b].fill(true);
        }
    }
    trechos(&toca, true).into_iter().filter(|(a, b)| b - a >= 3).collect()
}

/// Desloca o corpo para o pé apoiado não sair do lugar nem do chão. Entre um apoio e outro, a correção passa de uma para a
/// outra aos poucos: o salto continua salto.
fn prender_os_pes(a: &mut Animacao) {
    let n = a.quadros.len();
    // [pé][quadro]: onde está, e o quanto está acima do chão com ele apoiado
    let mut pes: [Vec<V3>; 2] = Default::default();
    let mut baixos: [Vec<f32>; 2] = Default::default();
    let altura = -a.posicoes0[PERNA[0] + 3][1];
    for q in &a.quadros {
        let m = a.mundo(&q.giros, q.quadril);
        for lado in 0..2 {
            let (t, p) = (m[PERNA[lado] + 2].0, m[PERNA[lado] + 3].0);
            pes[lado].push(meio(t, p));
            baixos[lado].push((t[1] - altura).min(p[1]));
        }
    }
    let menor: Vec<f32> = (0..n).map(|i| baixos[0][i].min(baixos[1][i])).collect();
    let chao: Vec<f32> = (0..n).map(|i| menor[i.saturating_sub(30)..(i + 31).min(n)].iter().copied().fold(f32::INFINITY, f32::min)).collect();
    let mut correcao = vec![([0.0f32; 3], 0.0f32); n];
    for lado in 0..2 {
        for (de, ate) in apoios(&pes[lado], &baixos[lado], &chao) {
            let k = (ate - de + 1) as f32;
            let onde = pes[lado][de..=ate].iter().fold([0.0; 3], |s, p| soma(s, escalar(*p, 1.0 / k)));
            for i in de..=ate {
                // entra e sai aos poucos, para a troca de um pé pelo outro não dar tranco
                let w = ((i - de + 1).min(ate - i + 1).min(5)) as f32 / 5.0;
                let c = [onde[0] - pes[lado][i][0], -baixos[lado][i], onde[2] - pes[lado][i][2]];
                correcao[i].0 = soma(correcao[i].0, escalar(c, w));
                correcao[i].1 += w;
            }
        }
    }
    let certos: Vec<(usize, V3)> = correcao.iter().enumerate().filter(|(_, c)| c.1 > 0.0).map(|(i, c)| (i, escalar(c.0, 1.0 / c.1))).collect();
    if certos.is_empty() {
        return;
    }
    for (i, q) in a.quadros.iter_mut().enumerate() {
        let p = certos.partition_point(|(k, _)| *k <= i);
        let antes = certos[p.max(1) - 1];
        let depois = certos.get(p).copied().unwrap_or(antes);
        let k = if depois.0 > antes.0 && i > antes.0 { (i - antes.0) as f32 / (depois.0 - antes.0) as f32 } else { 0.0 };
        q.quadril = soma(q.quadril, soma(escalar(antes.1, 1.0 - k), escalar(depois.1, k)));
    }
}

/// A animação inteira, a 30 quadros por segundo. `None` = ninguém foi visto.
pub fn montar(vistos: &[Option<Observado>], largura: f32, altura: f32, pes_no_chao: bool, suave: f32) -> Option<Animacao> {
    let mut v = preencher(vistos)?;
    // os pontos tremem de um quadro para outro: um pouco de suavização sempre, e o resto é escolha da pessoa
    let sigma = 1.0 + 2.0 * suave;
    for j in 0..PONTOS {
        let m = suavizar_numeros(&v.iter().map(|t| t.mundo[j]).collect::<Vec<_>>(), sigma);
        v.iter_mut().zip(m).for_each(|(t, m)| t.mundo[j] = m);
    }
    let posicoes0 = descanso(&v);
    let mut mundo: Vec<[Q4; N]> = v.iter().map(|t| giros_do_mundo(&t.mundo)).collect();
    // q e −q são a mesma rotação: a média pede o mesmo lado
    for i in 1..mundo.len() {
        let antes = mundo[i - 1];
        for (q, a) in mundo[i].iter_mut().zip(antes) {
            if (0..4).map(|k| q[k] * a[k]).sum::<f32>() < 0.0 {
                *q = q.map(|x| -x);
            }
        }
    }
    let mundo = suavizar(&mundo, sigma, |p| std::array::from_fn(|j| unitario(std::array::from_fn(|i| p.iter().map(|(w, q)| w * q[j][i]).sum()))));
    let quadris = caminho(&v, largura, altura, sigma + 1.0);
    let quadros = mundo
        .iter()
        .zip(quadris)
        .map(|(g, quadril)| Quadro {
            giros: (0..N).map(|i| if JUNTAS[i].1 < 0 { g[i] } else { unitario(vezes(inverso(g[JUNTAS[i].1 as usize]), g[i])) }).collect(),
            quadril,
        })
        .collect();
    let mut a = Animacao {
        nomes: JUNTAS.iter().map(|j| j.0.into()).collect(),
        pais: JUNTAS.iter().map(|j| j.1).collect(),
        giros0: vec![[0.0, 0.0, 0.0, 1.0]; N],
        posicoes0: posicoes0.to_vec(),
        quadros,
        fps: FPS,
    };
    if pes_no_chao {
        prender_os_pes(&mut a);
    }
    Some(a)
}

/// Quanto dos pontos principais esteve à vista; onde a pessoa não foi achada, zero.
pub fn confianca(vistos: &[Option<Observado>]) -> f32 {
    let soma: f32 = vistos.iter().flatten().map(|o| PRINCIPAIS.iter().map(|i| o.visivel[*i]).sum::<f32>() / PRINCIPAIS.len() as f32).sum();
    soma / vistos.len().max(1) as f32
}
