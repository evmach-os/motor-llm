//! De todas as pessoas achadas em cada quadro, a mesma do começo ao fim: uma caixa por quadro.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Caixa {
    pub x1: f32,
    pub y1: f32,
    pub x2: f32,
    pub y2: f32,
}

impl Caixa {
    fn area(&self) -> f32 {
        (self.x2 - self.x1).max(0.0) * (self.y2 - self.y1).max(0.0)
    }

    fn centro(&self) -> (f32, f32) {
        ((self.x1 + self.x2) / 2.0, (self.y1 + self.y2) / 2.0)
    }

    fn contem(&self, x: f32, y: f32) -> bool {
        (self.x1..=self.x2).contains(&x) && (self.y1..=self.y2).contains(&y)
    }

    fn distancia(&self, x: f32, y: f32) -> f32 {
        let c = self.centro();
        (c.0 - x).hypot(c.1 - y)
    }

    /// 0 a 1: quanto as duas se sobrepõem.
    fn sobreposicao(&self, o: &Caixa) -> f32 {
        let l = (self.x2.min(o.x2) - self.x1.max(o.x1)).max(0.0);
        let a = (self.y2.min(o.y2) - self.y1.max(o.y1)).max(0.0);
        let junto = l * a;
        junto / (self.area() + o.area() - junto).max(1e-6)
    }

    fn misturar(&self, o: &Caixa, k: f32) -> Caixa {
        let m = |a: f32, b: f32| a + (b - a) * k;
        Caixa { x1: m(self.x1, o.x1), y1: m(self.y1, o.y1), x2: m(self.x2, o.x2), y2: m(self.y2, o.y2) }
    }
}

/// Até onde procurar a pessoa, se ela não aparece logo no primeiro quadro (1 s).
const COMECO: usize = 30;

/// Uma caixa por quadro, e em quais a pessoa foi mesmo vista (nos outros, a caixa é interpolada). `ponto`, em pontos da imagem:
/// sobre quem seguir; sem ele, a maior.
pub fn seguir(quadros: &[Vec<Caixa>], ponto: Option<(f32, f32)>, largura: f32, altura: f32) -> Result<(Vec<Caixa>, Vec<bool>), String> {
    let inicio = quadros.iter().take(COMECO).enumerate().find_map(|(i, q)| {
        let c = match ponto {
            Some((x, y)) => q.iter().filter(|c| c.contem(x, y)).min_by(|a, b| a.distancia(x, y).total_cmp(&b.distancia(x, y))),
            None => q.iter().max_by(|a, b| a.area().total_cmp(&b.area())),
        };
        c.map(|c| (i, *c))
    });
    let (i0, primeira) = inicio.ok_or(if ponto.is_some() {
        "nenhuma pessoa foi achada no ponto marcado: marque o meio do corpo dela, no primeiro quadro do trecho"
    } else {
        "nenhuma pessoa foi achada no começo do trecho: comece quando ela já aparece inteira"
    })?;
    let mut vistas: Vec<Option<Caixa>> = vec![None; quadros.len()];
    vistas[i0] = Some(primeira);
    let (mut ultima, mut quando) = (primeira, i0);
    for (i, q) in quadros.iter().enumerate().skip(i0 + 1) {
        let igual = q.iter().max_by(|a, b| a.sobreposicao(&ultima).total_cmp(&b.sobreposicao(&ultima))).filter(|c| c.sobreposicao(&ultima) >= 0.2);
        // num movimento rápido, ou depois de sumir um instante, as caixas nem se tocam: vale a mais perto, do mesmo tamanho
        let alcance = (ultima.y2 - ultima.y1) * (0.4 + 0.05 * (i - quando) as f32).min(1.5);
        let (x, y) = ultima.centro();
        let perto = || {
            q.iter()
                .filter(|c| (0.5..=2.0).contains(&(c.area() / ultima.area().max(1.0))) && c.distancia(x, y) <= alcance)
                .min_by(|a, b| a.distancia(x, y).total_cmp(&b.distancia(x, y)))
        };
        if let Some(c) = igual.or_else(perto) {
            (vistas[i], ultima, quando) = (Some(*c), *c, i);
        }
    }
    let quantas = vistas.iter().flatten().count();
    if quantas * 4 < quadros.len() {
        return Err("a pessoa some na maior parte do trecho: escolha um trecho em que ela aparece inteira".into());
    }
    let cheias = suavizar(&preencher(&vistas));
    Ok((cheias.into_iter().map(|c| dentro(c, largura, altura)).collect(), vistas.iter().map(Option::is_some).collect()))
}

/// Onde a pessoa sumiu, em linha reta entre a última e a próxima vez; antes da primeira e depois da última, parada.
fn preencher(v: &[Option<Caixa>]) -> Vec<Caixa> {
    let conhecidas: Vec<(usize, Caixa)> = v.iter().enumerate().filter_map(|(i, c)| c.map(|c| (i, c))).collect();
    (0..v.len())
        .map(|i| {
            let p = conhecidas.partition_point(|(k, _)| *k <= i);
            match (p.checked_sub(1).map(|p| conhecidas[p]), conhecidas.get(p)) {
                (Some((a, ca)), Some((b, cb))) => ca.misturar(cb, (i - a) as f32 / (b - a) as f32),
                (Some((_, c)), None) => c,
                (None, Some((_, c))) => *c,
                (None, None) => unreachable!("há pelo menos uma caixa"),
            }
        })
        .collect()
}

/// A caixa treme de um quadro para o outro, e o tremor passa para o corpo: média de cinco quadros.
fn suavizar(v: &[Caixa]) -> Vec<Caixa> {
    (0..v.len())
        .map(|i| {
            let j = &v[i.saturating_sub(2)..(i + 3).min(v.len())];
            let m = |f: fn(&Caixa) -> f32| j.iter().map(f).sum::<f32>() / j.len() as f32;
            Caixa { x1: m(|c| c.x1), y1: m(|c| c.y1), x2: m(|c| c.x2), y2: m(|c| c.y2) }
        })
        .collect()
}

fn dentro(c: Caixa, l: f32, a: f32) -> Caixa {
    let (x1, y1) = (c.x1.clamp(0.0, l - 2.0), c.y1.clamp(0.0, a - 2.0));
    Caixa { x1, y1, x2: c.x2.clamp(x1 + 2.0, l), y2: c.y2.clamp(y1 + 2.0, a) }
}
