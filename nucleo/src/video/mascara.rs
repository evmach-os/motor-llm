//! A máscara de quem é trocado: achar o recorte do BiRefNet no quadro, escolher a pessoa pelo ponto, segui-la de um quadro
//! para o outro, alargar e amaciar a borda, e reduzir ao formato que o VACE lê. Só contas, sem processo nem arquivo.
//!
//! O BiRefNet separa o que está em destaque do fundo; ele não sabe o que é uma pessoa. Duas pessoas encostadas saem juntas.

use image::{RgbImage, RgbaImage};

/// Uma máscara do tamanho do quadro: `true` = a pessoa.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mascara {
    pub largura: usize,
    pub altura: usize,
    pub px: Vec<bool>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Caixa {
    pub x: u32,
    pub y: u32,
    pub largura: u32,
    pub altura: u32,
}

impl Mascara {
    pub fn vazia(largura: usize, altura: usize) -> Self {
        Self { largura, altura, px: vec![false; largura * altura] }
    }
    pub fn area(&self) -> usize {
        self.px.iter().filter(|p| **p).count()
    }
    pub fn unir(&mut self, outra: &Self) {
        self.px.iter_mut().zip(&outra.px).for_each(|(a, b)| *a |= b);
    }
    fn em_comum(&self, outra: &Self) -> usize {
        self.px.iter().zip(&outra.px).filter(|(a, b)| **a && **b).count()
    }
    pub fn caixa(&self) -> Option<Caixa> {
        let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
        for (i, _) in self.px.iter().enumerate().filter(|(_, p)| **p) {
            let (x, y) = (i % self.largura, i / self.largura);
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
        (x0 != usize::MAX).then(|| Caixa { x: x0 as u32, y: y0 as u32, largura: (x1 - x0 + 1) as u32, altura: (y1 - y0 + 1) as u32 })
    }
}

impl Caixa {
    /// Mais larga `parte` do lado maior em cada lado, sem sair do quadro.
    pub fn com_folga(self, parte: f32, largura: u32, altura: u32) -> Self {
        let f = (self.largura.max(self.altura) as f32 * parte) as u32;
        let (x, y) = (self.x.saturating_sub(f), self.y.saturating_sub(f));
        Self { x, y, largura: (self.x + self.largura + f).min(largura) - x, altura: (self.y + self.altura + f).min(altura) - y }
    }
}

// ─── o recorte do BiRefNet de volta ao quadro ────────────────────────────────────────────────────

/// O programa devolve um quadrado em volta do que recortou, sem redimensionar, com a cor multiplicada pela transparência, mas
/// não diz de onde o tirou. O lugar é onde os pontos opacos batem com a imagem que entrou.
pub fn localizar(original: &RgbImage, corte: &RgbaImage) -> Option<(i32, i32)> {
    let (l, a) = (original.width() as i32, original.height() as i32);
    let (cl, ca) = (corte.width() as i32, corte.height() as i32);
    let opaco = |x: i32, y: i32| x >= 0 && y >= 0 && x < cl && y < ca && corte.get_pixel(x as u32, y as u32)[3] >= 250;
    let cor = |x: i32, y: i32| corte.get_pixel(x as u32, y as u32).0.map(i32::from);
    // o que está dentro do quadro limita onde o recorte pode estar
    let (mut x0, mut y0, mut x1, mut y1) = (i32::MAX, i32::MAX, -1, -1);
    // os pontos com mais contraste em volta decidem: numa roupa lisa, muitos lugares parecem iguais
    let mut pontos: Vec<(i32, i32, i32)> = Vec::new();
    for y in 0..ca {
        for x in 0..cl {
            if corte.get_pixel(x as u32, y as u32)[3] > 204 {
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
            }
            if opaco(x, y) && opaco(x + 1, y) && opaco(x, y + 1) {
                let (c, d, b) = (cor(x, y), cor(x + 1, y), cor(x, y + 1));
                let contraste: i32 = (0..3).map(|k| (c[k] - d[k]).abs() + (c[k] - b[k]).abs()).sum();
                pontos.push((contraste, x, y));
            }
        }
    }
    if pontos.len() < 64 {
        return None;
    }
    pontos.sort_unstable_by_key(|p| std::cmp::Reverse(p.0));
    let passo = (pontos.len() / 100).max(1);
    let mut amostra: Vec<(i32, i32, [i32; 4])> = pontos.iter().take(300).map(|p| (p.1, p.2, cor(p.1, p.2))).collect();
    amostra.extend(pontos.iter().step_by(passo).map(|p| (p.1, p.2, cor(p.1, p.2))));
    let bruto = original.as_raw();
    let mut melhor = (i64::MAX, 0, 0);
    for oy in -y0..=(a - 1 - y1) {
        for ox in -x0..=(l - 1 - x1) {
            let mut soma = 0i64;
            for (x, y, c) in &amostra {
                let i = (((oy + y) * l + ox + x) * 3) as usize;
                soma += (0..3).map(|k| i64::from((i32::from(bruto[i + k]) - c[k]).abs())).sum::<i64>();
                if soma >= melhor.0 {
                    break;
                }
            }
            if soma < melhor.0 {
                melhor = (soma, ox, oy);
            }
        }
    }
    // a cor vem arredondada para baixo: o lugar certo erra uns 2 níveis por canal
    (melhor.0 <= amostra.len() as i64 * 3 * 6).then_some((melhor.1, melhor.2))
}

/// A máscara no tamanho do quadro, a partir do recorte de um pedaço dele. `None` = nada foi separado do fundo.
pub fn do_recorte(pedaco: &RgbImage, corte: &RgbaImage, onde: Caixa, largura: u32, altura: u32) -> Option<Mascara> {
    let (ox, oy) = localizar(pedaco, corte)?;
    let mut m = Mascara::vazia(largura as usize, altura as usize);
    for (x, y, p) in corte.enumerate_pixels() {
        let (px, py) = (x as i32 + ox, y as i32 + oy);
        if p[3] > 127 && px >= 0 && py >= 0 && px < pedaco.width() as i32 && py < pedaco.height() as i32 {
            let (qx, qy) = (onde.x as usize + px as usize, onde.y as usize + py as usize);
            if qx < m.largura && qy < m.altura {
                m.px[qy * m.largura + qx] = true;
            }
        }
    }
    (m.area() * 1000 > m.px.len()).then_some(m)
}

// ─── quem é a pessoa ─────────────────────────────────────────────────────────────────────────────

/// As partes separadas da máscara, da maior para a menor; os restos pequenos ficam de fora.
pub fn partes(m: &Mascara) -> Vec<Mascara> {
    let (l, a) = (m.largura, m.altura);
    let mut vista = vec![false; m.px.len()];
    let mut todas: Vec<Vec<usize>> = Vec::new();
    for i in 0..m.px.len() {
        if !m.px[i] || vista[i] {
            continue;
        }
        let (mut dela, mut fila) = (Vec::new(), vec![i]);
        vista[i] = true;
        while let Some(p) = fila.pop() {
            dela.push(p);
            let (x, y) = (p % l, p / l);
            let vizinhos = [(x > 0).then(|| p - 1), (x + 1 < l).then(|| p + 1), (y > 0).then(|| p - l), (y + 1 < a).then(|| p + l)];
            for v in vizinhos.into_iter().flatten() {
                if m.px[v] && !vista[v] {
                    vista[v] = true;
                    fila.push(v);
                }
            }
        }
        if dela.len() * 1000 > m.px.len() {
            todas.push(dela);
        }
    }
    todas.sort_by_key(|p| std::cmp::Reverse(p.len()));
    todas
        .into_iter()
        .map(|p| {
            let mut m = Mascara::vazia(l, a);
            p.into_iter().for_each(|i| m.px[i] = true);
            m
        })
        .collect()
}

/// A parte sob o ponto (0..1), ou a mais perto dele; sem ponto, a maior.
pub fn escolher(m: &Mascara, ponto: Option<(f32, f32)>) -> Option<Mascara> {
    let mut todas = partes(m);
    let Some((x, y)) = ponto else { return (!todas.is_empty()).then(|| todas.swap_remove(0)) };
    let (px, py) = ((x * m.largura as f32) as i64, (y * m.altura as f32) as i64);
    let perto = (m.largura.max(m.altura) as i64 / 25).pow(2);
    let distancia = |p: &Mascara| {
        p.px.iter().enumerate().filter(|(_, v)| **v).map(|(i, _)| ((i % m.largura) as i64 - px).pow(2) + ((i / m.largura) as i64 - py).pow(2)).min().unwrap_or(i64::MAX)
    };
    let (d, i) = todas.iter().enumerate().map(|(i, p)| (distancia(p), i)).min()?;
    (d <= perto).then(|| todas.swap_remove(i))
}

/// A mesma pessoa no quadro seguinte: a parte que mais se sobrepõe à anterior, com um tamanho parecido.
pub fn seguir(antes: &Mascara, agora: &Mascara) -> Option<Mascara> {
    let area = antes.area().max(1);
    partes(agora)
        .into_iter()
        .map(|p| (antes.em_comum(&p), p))
        .filter(|(c, p)| {
            let dela = p.area();
            *c * 5 >= area.min(dela) && dela * 5 >= area * 2 && dela * 2 <= area * 5
        })
        .max_by_key(|x| x.0)
        .map(|x| x.1)
}

// ─── borda ───────────────────────────────────────────────────────────────────────────────────────

/// Soma de uma janela de `r` para cada lado, nas linhas e depois nas colunas.
fn janela(px: &[u32], l: usize, a: usize, r: usize) -> Vec<u32> {
    let passar = |de: &[u32], n: usize, m: usize, i: &dyn Fn(usize, usize) -> usize| {
        let mut para = vec![0u32; de.len()];
        let mut somas = vec![0u32; n + 1];
        for j in 0..m {
            for k in 0..n {
                somas[k + 1] = somas[k] + de[i(k, j)];
            }
            for k in 0..n {
                para[i(k, j)] = somas[(k + r + 1).min(n)] - somas[k.saturating_sub(r)];
            }
        }
        para
    };
    let linhas = passar(px, l, a, &|k, j| j * l + k);
    passar(&linhas, a, l, &|k, j| k * l + j)
}

/// Alarga `r` pontos para todos os lados.
pub fn alargar(m: &Mascara, r: usize) -> Mascara {
    let n: Vec<u32> = m.px.iter().map(|p| u32::from(*p)).collect();
    // em duas passagens: a soma da linha pode passar do que cabe na conta da coluna, mas aqui só importa se é zero
    Mascara { px: janela(&n, m.largura, m.altura, r).into_iter().map(|s| s > 0).collect(), ..*m }
}

/// Quanto do resultado entra em cada ponto (0..255): cheio na pessoa, caindo até zero dentro da máscara `dura`.
pub fn suave(m: &Mascara, r: usize) -> Vec<u8> {
    let borda = (r / 3).max(1);
    let dura = alargar(m, r);
    let miolo: Vec<u32> = alargar(m, r - borda.min(r)).px.iter().map(|p| u32::from(*p)).collect();
    let soma = janela(&miolo, m.largura, m.altura, borda);
    // na beira do quadro a janela é menor: conta só o que existe
    let cheia = janela(&vec![1; miolo.len()], m.largura, m.altura, borda);
    soma.iter().zip(&cheia).zip(&dura.px).zip(&m.px).map(|(((s, c), d), dentro)| if *dentro { 255 } else if *d { (s * 255 / (*c).max(1)) as u8 } else { 0 }).collect()
}

/// `a` onde o peso é 0, `b` onde é 255.
pub fn misturar(a: &mut [u8], b: &[u8], pesos: &[u8]) {
    for ((a, b), p) in a.as_chunks_mut::<3>().0.iter_mut().zip(b.as_chunks::<3>().0).zip(pesos) {
        let p = u32::from(*p);
        for k in 0..3 {
            a[k] = ((u32::from(a[k]) * (255 - p) + u32::from(b[k]) * p + 127) / 255) as u8;
        }
    }
}

// ─── o formato do VACE ───────────────────────────────────────────────────────────────────────────

/// A `vace_mask` do VACE (`vace_encode_masks` do código oficial): cada célula de 8×8 pontos vira 64 canais (linha × 8 +
/// coluna), e no tempo fica o quadro mais perto do centro de cada quadro latente. `mudar[quadro][ponto]`: 1 = o modelo refaz.
/// Em ordem C, `[1, 64, T, A/8, L/8]`: o `tensor::load` do sd-cli lê as dimensões ao contrário, `[L/8, A/8, T, 64, 1]`.
pub fn latente(mudar: &[Vec<bool>], largura: usize, altura: usize) -> (Vec<usize>, Vec<f32>) {
    let (f, t) = (mudar.len(), mudar.len().div_ceil(4));
    let (l8, a8) = (largura / 8, altura / 8);
    let mut v = Vec::with_capacity(64 * t * l8 * a8);
    for canal in 0..64 {
        let (linha, coluna) = (canal / 8, canal % 8);
        for ti in 0..t {
            // "nearest-exact"
            let quadro = &mudar[(((2 * ti + 1) * f) / (2 * t)).min(f - 1)];
            for y in 0..a8 {
                v.extend((0..l8).map(|x| f32::from(u8::from(quadro[(y * 8 + linha) * largura + x * 8 + coluna]))));
            }
        }
    }
    (vec![1, 64, t, a8, l8], v)
}

/// Um `.npy` (versão 1.0, float32, ordem C).
pub fn npy(forma: &[usize], dados: &[f32]) -> Vec<u8> {
    let forma: Vec<String> = forma.iter().map(ToString::to_string).collect();
    let mut cab = format!("{{'descr': '<f4', 'fortran_order': False, 'shape': ({}), }}", forma.join(", "));
    // o cabeçalho inteiro ocupa um múltiplo de 64 e acaba em \n
    while (10 + cab.len() + 1) % 64 != 0 {
        cab.push(' ');
    }
    cab.push('\n');
    let mut b = b"\x93NUMPY\x01\x00".to_vec();
    b.extend((cab.len() as u16).to_le_bytes());
    b.extend(cab.as_bytes());
    b.extend(dados.iter().flat_map(|x| x.to_le_bytes()));
    b
}
