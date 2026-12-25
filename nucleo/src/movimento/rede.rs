//! Roda uma rede no formato TFLite, na CPU, só com as operações que o BlazePose usa. Escrito aqui para o caminho livre não
//! precisar de outro programa nem de DLL.
//!
//! O arquivo é um FlatBuffer (schema.fbs do TensorFlow Lite); os números dos campos abaixo são a ordem deles nas tabelas. Os
//! dados são sempre [1, altura, largura, canais], e o 1 fica de fora.

use rayon::prelude::*;

/// Saídas calculadas juntas: dois registradores de 256 bits.
const L: usize = 16;

// ─── ler ─────────────────────────────────────────────────────────────────────────────────────────

fn u16_em(b: &[u8], p: usize) -> Option<u16> {
    b.get(p..p.checked_add(2)?)?.try_into().ok().map(u16::from_le_bytes)
}

fn u32_em(b: &[u8], p: usize) -> Option<u32> {
    b.get(p..p.checked_add(4)?)?.try_into().ok().map(u32::from_le_bytes)
}

fn segue(b: &[u8], p: usize) -> Option<usize> {
    p.checked_add(u32_em(b, p)? as usize)
}

#[derive(Clone, Copy)]
struct Tabela<'a> {
    b: &'a [u8],
    p: usize,
}

impl<'a> Tabela<'a> {
    fn raiz(b: &'a [u8]) -> Option<Self> {
        Some(Self { b, p: segue(b, 0)? })
    }

    /// Onde está o campo; `None` = vale o padrão.
    fn campo(&self, i: usize) -> Option<usize> {
        let v = (self.p as i64 - i64::from(u32_em(self.b, self.p)? as i32)).try_into().ok()?;
        let k = 4 + 2 * i;
        let o = if k < usize::from(u16_em(self.b, v)?) { u16_em(self.b, v + k)? } else { 0 };
        (o != 0).then(|| self.p + usize::from(o))
    }

    fn i8(&self, i: usize) -> i8 {
        self.campo(i).and_then(|p| self.b.get(p)).map_or(0, |b| *b as i8)
    }

    fn u32(&self, i: usize) -> u32 {
        self.campo(i).and_then(|p| u32_em(self.b, p)).unwrap_or(0)
    }

    fn tabela(&self, i: usize) -> Option<Self> {
        Some(Self { b: self.b, p: segue(self.b, self.campo(i)?)? })
    }

    fn vetor(&self, i: usize, bytes: usize) -> Option<&'a [u8]> {
        let p = segue(self.b, self.campo(i)?)?;
        let n = (u32_em(self.b, p)? as usize).checked_mul(bytes)?;
        self.b.get(p + 4..(p + 4).checked_add(n)?)
    }

    fn inteiros(&self, i: usize) -> Vec<i32> {
        self.vetor(i, 4).map(inteiros).unwrap_or_default()
    }

    fn tabelas(&self, i: usize) -> Option<Vec<Self>> {
        let Some(c) = self.campo(i) else { return Some(Vec::new()) };
        let p = segue(self.b, c)?;
        let n = self.vetor(i, 4)?.len() / 4;
        (0..n).map(|k| Some(Self { b: self.b, p: segue(self.b, p + 4 + 4 * k)? })).collect()
    }

    fn texto(&self, i: usize) -> &'a str {
        self.vetor(i, 1).and_then(|b| std::str::from_utf8(b).ok()).unwrap_or_default()
    }
}

fn inteiros(b: &[u8]) -> Vec<i32> {
    b.as_chunks::<4>().0.iter().map(|b| i32::from_le_bytes(*b)).collect()
}

/// Meia precisão para simples.
pub(super) fn de_f16(m: u16) -> f32 {
    let (sinal, e, f) = (if m >> 15 == 1 { -1.0 } else { 1.0 }, i32::from(m >> 10 & 31), f32::from(m & 1023));
    sinal
        * match e {
            0 => f * 2f32.powi(-24),
            31 => if f == 0.0 { f32::INFINITY } else { f32::NAN },
            _ => (1.0 + f / 1024.0) * 2f32.powi(e - 15),
        }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Ativacao {
    Nenhuma,
    Relu,
    Relu6,
}

impl Ativacao {
    fn ler(n: i8) -> Option<Self> {
        Some(match n {
            0 => Self::Nenhuma,
            1 => Self::Relu,
            3 => Self::Relu6,
            _ => return None,
        })
    }

    #[inline(always)]
    fn em(self, x: f32) -> f32 {
        match self {
            Self::Nenhuma => x,
            Self::Relu => x.max(0.0),
            Self::Relu6 => x.clamp(0.0, 6.0),
        }
    }
}

/// Altura, largura e canais.
pub(super) type Forma = [usize; 3];

#[derive(Clone, Copy)]
pub(super) struct Janela {
    pub altura: usize,
    pub largura: usize,
    pub passo: [usize; 2],
    /// o que falta antes da primeira linha e da primeira coluna
    pub margem: [usize; 2],
}

impl Janela {
    /// A conta de "SAME" do TensorFlow, ou nenhuma margem ("VALID").
    fn nova(entra: Forma, sai: Forma, altura: usize, largura: usize, passo: [usize; 2], mesma: bool) -> Option<Self> {
        let mut margem = [0; 2];
        for (d, k) in [(0, altura), (1, largura)] {
            if passo[d] == 0 || sai[d] == 0 || entra[d] == 0 {
                return None;
            }
            let usa = (sai[d] - 1) * passo[d] + k;
            if mesma {
                margem[d] = usa.saturating_sub(entra[d]) / 2;
            } else if usa > entra[d] {
                return None;
            }
        }
        Some(Self { altura, largura, passo, margem })
    }
}

enum Conta {
    /// antes de cada dimensão
    Borda([usize; 3]),
    Conv { j: Janela, pesos: Vec<[f32; L]>, vies: Vec<f32>, a: Ativacao },
    /// um filtro por canal
    PorCanal { j: Janela, pesos: Vec<f32>, vies: Vec<f32>, a: Ativacao },
    Soma(Ativacao),
    Ampliar,
    /// canais viram altura e largura
    Espalhar(usize),
    Maior(Janela),
    Logistica,
    Copiar,
    Juntar,
}

struct Passo {
    conta: Conta,
    entram: Vec<usize>,
    sai: usize,
}

pub struct Rede {
    formas: Vec<Forma>,
    passos: Vec<Passo>,
    /// o último passo que usa cada dado: depois dele a memória é solta
    ultimo: Vec<usize>,
    entrada: usize,
    saidas: Vec<usize>,
}

/// [1, altura, largura, canais]; com menos dimensões, a altura e a largura são 1.
fn forma(v: &[i32]) -> Option<Forma> {
    let v: Vec<usize> = v.iter().map(|x| usize::try_from(*x).ok()).collect::<Option<_>>()?;
    match v[..] {
        [1, a, l, c] => Some([a, l, c]),
        [1, l, c] => Some([1, l, c]),
        [1, c] => Some([1, 1, c]),
        // pesos e constantes: nunca passam pela conta como dado
        _ => Some([0; 3]),
    }
}

const TAMANHO_MAX: usize = 1 << 28;

fn tamanho(v: &[i32]) -> Option<usize> {
    v.iter().try_fold(1usize, |n, x| n.checked_mul(usize::try_from(*x).ok()?)).filter(|n| *n <= TAMANHO_MAX)
}

/// Os números de um dado constante, por extenso mesmo quando ele vem esparso.
fn constante(t: &Tabela, buffers: &[Tabela]) -> Option<Vec<f32>> {
    let b = buffers.get(t.u32(2) as usize)?.vetor(0, 1).filter(|b| !b.is_empty())?;
    let v: Vec<f32> = match t.i8(1) {
        0 => b.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect(),
        1 => b.as_chunks::<2>().0.iter().map(|b| de_f16(u16::from_le_bytes(*b))).collect(),
        _ => return None,
    };
    let formato = t.inteiros(0);
    let n = tamanho(&formato)?;
    match t.tabela(6) {
        None => (v.len() == n).then_some(v),
        Some(e) => {
            // só a última dimensão é esparsa, na ordem normal: é como o conversor grava os pesos desta rede
            let d = e.tabelas(2)?;
            let (ultima, antes) = d.split_last()?;
            let normal = e.inteiros(0).iter().copied().eq(0..formato.len() as i32) && e.inteiros(1).is_empty();
            if !normal || ultima.i8(0) != 1 || antes.iter().any(|x| x.i8(0) != 0) {
                return None;
            }
            // campo 2 = o tipo da lista, 3 = a lista; idem em 4 e 5
            let lista = |i: usize| -> Option<Vec<usize>> {
                let t = ultima.tabela(i + 1)?;
                Some(match ultima.i8(i) {
                    1 => t.inteiros(0).into_iter().map(|x| x as u32 as usize).collect(),
                    2 => t.vetor(0, 2)?.as_chunks::<2>().0.iter().map(|b| usize::from(u16::from_le_bytes(*b))).collect(),
                    3 => t.vetor(0, 1)?.iter().map(|b| usize::from(*b)).collect(),
                    _ => return None,
                })
            };
            espalhar(&v, &lista(2)?, &lista(4)?, n, usize::try_from(*formato.last()?).ok()?)
        }
    }
}

/// Linhas esparsas (onde cada uma começa, e a coluna de cada número) por extenso.
pub(super) fn espalhar(v: &[f32], comeco: &[usize], colunas: &[usize], n: usize, largura: usize) -> Option<Vec<f32>> {
    if largura == 0 || comeco.len() != n / largura + 1 || v.len() != colunas.len() {
        return None;
    }
    let mut s = vec![0.0; n];
    for (linha, faixa) in s.chunks_exact_mut(largura).zip(comeco.windows(2)) {
        for i in faixa[0]..faixa[1] {
            *linha.get_mut(*colunas.get(i)?)? = *v.get(i)?;
        }
    }
    Some(s)
}

/// Agrupa os filtros de `L` em `L`, na ordem em que a conta os lê; o que sobra no último grupo é zero.
pub(super) fn empacotar(pesos: &[f32], saem: usize) -> Vec<[f32; L]> {
    let n = pesos.len() / saem.max(1);
    let mut v = Vec::with_capacity(saem.div_ceil(L) * n);
    for grupo in (0..saem).step_by(L) {
        for i in 0..n {
            v.push(std::array::from_fn(|k| if grupo + k < saem { pesos[(grupo + k) * n + i] } else { 0.0 }));
        }
    }
    v
}

impl Rede {
    /// `saidas`: os nomes das que interessam. O que só serve às outras nem é calculado.
    pub fn ler(b: &[u8], saidas: &[&str]) -> Result<Self, String> {
        Self::montar(b, saidas).ok_or_else(|| "a rede de pontos do corpo não é a esperada: remova o modelo e baixe de novo".into())
    }

    fn montar(b: &[u8], nomes: &[&str]) -> Option<Self> {
        let m = Tabela::raiz(b)?;
        let codigos: Vec<u32> = m.tabelas(1)?.iter().map(|c| c.u32(3).max(c.i8(0) as u8 as u32)).collect();
        let g = *m.tabelas(2)?.first()?;
        let buffers = m.tabelas(4)?;
        let ts = g.tabelas(0)?;
        let formas: Vec<Forma> = ts.iter().map(|t| forma(&t.inteiros(0))).collect::<Option<_>>()?;
        let indices = |t: &Tabela, i: usize| -> Option<Vec<usize>> { t.inteiros(i).into_iter().map(|x| usize::try_from(x).ok().filter(|x| *x < ts.len())).collect() };
        let entrada = *indices(&g, 1)?.first()?;
        let todas = indices(&g, 2)?;
        let saidas: Vec<usize> = nomes.iter().map(|n| todas.iter().copied().find(|i| ts[*i].texto(3) == *n)).collect::<Option<_>>()?;

        let mut fixos: Vec<Option<Vec<f32>>> = ts.iter().map(|t| constante(t, &buffers)).collect();
        let mut serve = vec![false; ts.len()];
        saidas.iter().for_each(|i| serve[*i] = true);
        let ops = g.tabelas(3)?;
        let mut passos = Vec::new();
        // DEQUANTIZE e DENSIFY só abrem pesos, e `constante` já os abriu: aqui mudam de lugar
        for o in &ops {
            if matches!(codigos.get(o.u32(0) as usize)?, 6 | 124) {
                let (e, s) = (*indices(o, 1)?.first()?, *indices(o, 2)?.first()?);
                fixos[s] = Some(fixos[e].take()?);
            }
        }
        for o in ops.iter().rev() {
            let codigo = *codigos.get(o.u32(0) as usize)?;
            let sai = *indices(o, 2)?.first()?;
            if matches!(codigo, 6 | 124) || !serve[sai] {
                continue;
            }
            let entram = indices(o, 1)?;
            let e = *entram.first()?;
            let vazia = Tabela { b, p: usize::MAX };
            let op = o.tabela(4).unwrap_or(vazia);
            let (fe, fs) = (formas[e], formas[sai]);
            let area = |f: Forma| f[0] * f[1] * f[2];
            let mut dados = 1;
            // stride_w vem antes de stride_h na tabela
            let janela = |a: usize, l: usize| Janela::nova(fe, fs, a, l, [op.u32(2) as usize, op.u32(1) as usize], op.i8(0) == 0);
            let conta = match codigo {
                0 => {
                    dados = 2;
                    let a = Ativacao::ler(op.i8(0))?;
                    (fe == formas[*entram.get(1)?] && fe == fs).then_some(Conta::Soma(a))?
                }
                2 => {
                    dados = entram.len();
                    let soma: usize = entram.iter().map(|i| formas[*i][1]).sum();
                    let certo = entram.iter().all(|i| formas[*i][0] == 1 && formas[*i][2] == fs[2]) && op.u32(0) == 1 && fs[0] == 1;
                    (certo && soma == fs[1]).then_some(Conta::Juntar)?
                }
                3 | 4 => {
                    let (p, v) = (*entram.get(1)?, *entram.get(2)?);
                    let f = ts[p].inteiros(0);
                    let [n, a, l, c] = f[..] else { return None };
                    let (n, a, l, c) = (n as usize, a as usize, l as usize, c as usize);
                    let (pesos, vies) = (fixos[p].clone()?, fixos[v].clone()?);
                    let j = janela(a, l)?;
                    if vies.len() != fs[2] {
                        return None;
                    }
                    if codigo == 3 {
                        // dilatação ausente é 1
                        if n != fs[2] || c != fe[2] || op.u32(4) > 1 || op.u32(5) > 1 {
                            return None;
                        }
                        Conta::Conv { j, pesos: empacotar(&pesos, n), vies, a: Ativacao::ler(op.i8(3))? }
                    } else {
                        if n != 1 || c != fs[2] || c != fe[2] || op.u32(5) > 1 || op.u32(6) > 1 {
                            return None;
                        }
                        Conta::PorCanal { j, pesos, vies, a: Ativacao::ler(op.i8(4))? }
                    }
                }
                5 => {
                    let k = op.u32(0) as usize;
                    (k > 0 && fe[2] == fs[2] * k * k && fs[0] == fe[0] * k && fs[1] == fe[1] * k).then_some(Conta::Espalhar(k))?
                }
                14 => (fe == fs).then_some(Conta::Logistica)?,
                17 => {
                    let j = janela(op.u32(4) as usize, op.u32(3) as usize)?;
                    (fe[2] == fs[2] && j.altura > 0 && j.largura > 0 && op.i8(5) == 0).then_some(Conta::Maior(j))?
                }
                22 => (area(fe) == area(fs)).then_some(Conta::Copiar)?,
                23 => {
                    // só o centro do ponto (half_pixel_centers), sem alinhar os cantos
                    (fe[2] == fs[2] && op.i8(2) == 0 && op.i8(3) == 1).then_some(Conta::Ampliar)?
                }
                34 => {
                    let t = ts.get(*entram.get(1)?)?;
                    let v = inteiros(buffers.get(t.u32(2) as usize)?.vetor(0, 1)?);
                    let antes = |d: usize| v.get(2 * d).and_then(|x| usize::try_from(*x).ok());
                    let a = [antes(1)?, antes(2)?, antes(3)?];
                    ((0..3).all(|d| a[d] + fe[d] <= fs[d])).then_some(Conta::Borda(a))?
                }
                _ => return None,
            };
            let entram = entram[..dados].to_vec();
            // nenhum dado de conta pode ser um peso
            if entram.iter().any(|i| area(formas[*i]) == 0) || area(fs) == 0 || area(fs) > TAMANHO_MAX {
                return None;
            }
            entram.iter().for_each(|i| serve[*i] = true);
            passos.push(Passo { conta, entram, sai });
        }
        passos.reverse();
        let mut ultimo = vec![0; ts.len()];
        for (k, p) in passos.iter().enumerate() {
            p.entram.iter().for_each(|i| ultimo[*i] = k);
        }
        saidas.iter().for_each(|i| ultimo[*i] = usize::MAX);
        Some(Self { formas, passos, ultimo, entrada, saidas })
    }

    /// `entrada`: altura × largura × canais. As saídas vêm na ordem pedida em `ler`.
    pub fn rodar(&self, entrada: Vec<f32>) -> Vec<Vec<f32>> {
        let mut dados: Vec<Option<Vec<f32>>> = vec![None; self.formas.len()];
        dados[self.entrada] = Some(entrada);
        for (k, p) in self.passos.iter().enumerate() {
            let (fe, fs) = (self.formas[p.entram[0]], self.formas[p.sai]);
            let e = |i: usize| dados[p.entram[i]].as_deref().expect("os passos vêm em ordem");
            let mut s = vec![0.0f32; fs[0] * fs[1] * fs[2]];
            match &p.conta {
                Conta::Borda(antes) => borda(e(0), fe, &mut s, fs, *antes),
                Conta::Conv { j, pesos, vies, a } => conv(e(0), fe, &mut s, fs, j, pesos, vies, *a),
                Conta::PorCanal { j, pesos, vies, a } => por_canal(e(0), fe, &mut s, fs, j, pesos, vies, *a),
                Conta::Soma(a) => s.iter_mut().zip(e(0)).zip(e(1)).for_each(|((s, x), y)| *s = a.em(x + y)),
                Conta::Ampliar => ampliar(e(0), fe, &mut s, fs),
                Conta::Espalhar(b) => em_blocos(e(0), fe, &mut s, fs, *b),
                Conta::Maior(j) => maior(e(0), fe, &mut s, fs, j),
                Conta::Logistica => s.iter_mut().zip(e(0)).for_each(|(s, x)| *s = logistica(*x)),
                Conta::Copiar => s.copy_from_slice(e(0)),
                Conta::Juntar => {
                    let mut resto = &mut s[..];
                    for i in 0..p.entram.len() {
                        let (a, b) = resto.split_at_mut(e(i).len());
                        a.copy_from_slice(e(i));
                        resto = b;
                    }
                }
            }
            p.entram.iter().filter(|i| self.ultimo[**i] == k).for_each(|i| dados[*i] = None);
            dados[p.sai] = Some(s);
        }
        self.saidas.iter().map(|i| dados[*i].take().unwrap_or_default()).collect()
    }
}

// ─── as contas ───────────────────────────────────────────────────────────────────────────────────

pub(super) fn logistica(x: f32) -> f32 {
    1.0 / (1.0 + (-x).exp())
}

fn borda(e: &[f32], fe: Forma, s: &mut [f32], fs: Forma, antes: [usize; 3]) {
    for y in 0..fe[0] {
        for x in 0..fe[1] {
            let (de, para) = ((y * fe[1] + x) * fe[2], ((y + antes[0]) * fs[1] + x + antes[1]) * fs[2] + antes[2]);
            s[para..para + fe[2]].copy_from_slice(&e[de..de + fe[2]]);
        }
    }
}

/// `P` pontos de uma vez contra `L` filtros. Embutida em cada versão, para o compilador usar as instruções dela.
#[inline(always)]
fn nucleo<const P: usize, const FMA: bool>(x: &[f32], pesos: &[[f32; L]], s: &mut [[f32; L]; P]) {
    let n = pesos.len();
    let x: [&[f32]; P] = std::array::from_fn(|p| &x[p * n..(p + 1) * n]);
    let mut acc = *s;
    for (i, w) in pesos.iter().enumerate() {
        for p in 0..P {
            let v = x[p][i];
            for k in 0..L {
                acc[p][k] = if FMA { v.mul_add(w[k], acc[p][k]) } else { acc[p][k] + v * w[k] };
            }
        }
    }
    *s = acc;
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
fn nucleo_avx2<const P: usize>(x: &[f32], pesos: &[[f32; L]], s: &mut [[f32; L]; P]) {
    nucleo::<P, true>(x, pesos, s);
}

fn tem_avx2() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        std::arch::is_x86_feature_detected!("avx2") && std::arch::is_x86_feature_detected!("fma")
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        false
    }
}

/// `P` pontos seguidos da saída, com todos os filtros.
fn pontos<const P: usize>(x: &[f32], pesos: &[[f32; L]], vies: &[f32], s: &mut [f32], a: Ativacao, avx2: bool) {
    let (saem, n) = (vies.len(), x.len() / P);
    for (g, w) in pesos.chunks_exact(n).enumerate() {
        let k = L.min(saem - g * L);
        let mut acc = [std::array::from_fn(|i| if i < k { vies[g * L + i] } else { 0.0 }); P];
        #[cfg(target_arch = "x86_64")]
        if avx2 {
            // SAFETY: `tem_avx2` confirmou as duas extensões neste processador.
            unsafe { nucleo_avx2::<P>(x, w, &mut acc) };
        }
        if !avx2 {
            nucleo::<P, false>(x, w, &mut acc);
        }
        for (p, acc) in acc.iter().enumerate() {
            let de = p * saem + g * L;
            s[de..de + k].iter_mut().zip(acc).for_each(|(s, v)| *s = a.em(*v));
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn conv(e: &[f32], fe: Forma, s: &mut [f32], fs: Forma, j: &Janela, pesos: &[[f32; L]], vies: &[f32], a: Ativacao) {
    let avx2 = tem_avx2();
    let n = j.altura * j.largura * fe[2];
    let direto = n == fe[2] && j.passo == [1, 1];
    s.par_chunks_mut(fs[1] * fs[2]).enumerate().for_each_init(
        || vec![0.0f32; if direto { 0 } else { n }],
        |bloco, (y, linha)| {
            if direto {
                let x = &e[y * fe[1] * n..(y + 1) * fe[1] * n];
                for (x, s) in x.chunks(4 * n).zip(linha.chunks_mut(4 * fs[2])) {
                    if x.len() == 4 * n {
                        pontos::<4>(x, pesos, vies, s, a, avx2);
                    } else {
                        x.chunks_exact(n).zip(s.chunks_exact_mut(fs[2])).for_each(|(x, s)| pontos::<1>(x, pesos, vies, s, a, avx2));
                    }
                }
                return;
            }
            for (x, s) in linha.chunks_exact_mut(fs[2]).enumerate() {
                bloco.fill(0.0);
                for ky in 0..j.altura {
                    let Some(ly) = (y * j.passo[0] + ky).checked_sub(j.margem[0]).filter(|v| *v < fe[0]) else { continue };
                    for kx in 0..j.largura {
                        let Some(lx) = (x * j.passo[1] + kx).checked_sub(j.margem[1]).filter(|v| *v < fe[1]) else { continue };
                        let (de, para) = ((ly * fe[1] + lx) * fe[2], (ky * j.largura + kx) * fe[2]);
                        bloco[para..para + fe[2]].copy_from_slice(&e[de..de + fe[2]]);
                    }
                }
                pontos::<1>(bloco, pesos, vies, s, a, avx2);
            }
        },
    );
}

#[allow(clippy::too_many_arguments)]
pub(super) fn por_canal(e: &[f32], fe: Forma, s: &mut [f32], fs: Forma, j: &Janela, pesos: &[f32], vies: &[f32], a: Ativacao) {
    let c = fs[2];
    s.par_chunks_mut(fs[1] * c).enumerate().for_each(|(y, linha)| {
        for (x, s) in linha.chunks_exact_mut(c).enumerate() {
            s.copy_from_slice(vies);
            for ky in 0..j.altura {
                let Some(ly) = (y * j.passo[0] + ky).checked_sub(j.margem[0]).filter(|v| *v < fe[0]) else { continue };
                for kx in 0..j.largura {
                    let Some(lx) = (x * j.passo[1] + kx).checked_sub(j.margem[1]).filter(|v| *v < fe[1]) else { continue };
                    let (de, p) = ((ly * fe[1] + lx) * c, (ky * j.largura + kx) * c);
                    for ((s, e), w) in s.iter_mut().zip(&e[de..de + c]).zip(&pesos[p..p + c]) {
                        *s += e * w;
                    }
                }
            }
            s.iter_mut().for_each(|v| *v = a.em(*v));
        }
    });
}

fn maior(e: &[f32], fe: Forma, s: &mut [f32], fs: Forma, j: &Janela) {
    let c = fs[2];
    s.fill(f32::NEG_INFINITY);
    for (i, s) in s.chunks_exact_mut(c).enumerate() {
        let (y, x) = (i / fs[1], i % fs[1]);
        for ky in 0..j.altura {
            for kx in 0..j.largura {
                let ly = (y * j.passo[0] + ky).checked_sub(j.margem[0]).filter(|v| *v < fe[0]);
                let lx = (x * j.passo[1] + kx).checked_sub(j.margem[1]).filter(|v| *v < fe[1]);
                let (Some(ly), Some(lx)) = (ly, lx) else { continue };
                let de = (ly * fe[1] + lx) * c;
                s.iter_mut().zip(&e[de..de + c]).for_each(|(s, e)| *s = s.max(*e));
            }
        }
    }
}

/// Bilinear, com o ponto no meio do quadradinho.
pub(super) fn ampliar(e: &[f32], fe: Forma, s: &mut [f32], fs: Forma) {
    let onde = |i: usize, entra: usize, sai: usize| {
        let v = ((i as f32 + 0.5) * entra as f32 / sai as f32 - 0.5).clamp(0.0, (entra - 1) as f32);
        (v as usize, (v as usize + 1).min(entra - 1), v.fract())
    };
    let c = fs[2];
    for (i, s) in s.chunks_exact_mut(c).enumerate() {
        let (y0, y1, ky) = onde(i / fs[1], fe[0], fs[0]);
        let (x0, x1, kx) = onde(i % fs[1], fe[1], fs[1]);
        let p = |y: usize, x: usize| &e[(y * fe[1] + x) * c..][..c];
        let (a, b, d, f) = (p(y0, x0), p(y0, x1), p(y1, x0), p(y1, x1));
        for k in 0..c {
            let (cima, baixo) = (a[k] + (b[k] - a[k]) * kx, d[k] + (f[k] - d[k]) * kx);
            s[k] = cima + (baixo - cima) * ky;
        }
    }
}

pub(super) fn em_blocos(e: &[f32], fe: Forma, s: &mut [f32], fs: Forma, b: usize) {
    let c = fs[2];
    for (i, s) in s.chunks_exact_mut(c).enumerate() {
        let (y, x) = (i / fs[1], i % fs[1]);
        let de = (y / b * fe[1] + x / b) * fe[2] + ((y % b) * b + x % b) * c;
        s.copy_from_slice(&e[de..de + c]);
    }
}
