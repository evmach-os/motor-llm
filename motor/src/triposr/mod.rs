//! TripoSR (Tripo AI e Stability AI, licença MIT) dentro do motor: uma imagem vira uma malha com cor por vértice.
//!
//! ```text
//! imagem ─ ViT DINO (1025 fichas) ─ transformer do triplano (3 × 32 × 32) ─ 3 planos 64 × 64 × 40
//!                                         MLP em cada ponto do espaço ─ densidade e cor ─ marching cubes
//! ```
//!
//! Os pesos ficam no disco: cada camada é lida, usada e solta antes da próxima. Custa um segundo e deixa o pico longe do
//! tamanho do checkpoint (1,6 GB), na placa e na RAM. Conferido camada a camada com o PyTorch (`docs/3D.md`).

pub mod ckpt;
mod conta;
pub mod malha;

use anyhow::{Result, bail, ensure};
use ckpt::Ckpt;
#[cfg(feature = "cuda")]
use conta::Placa;
use conta::{Conta, Cpu, Linear};
use malha::Malha;
use std::path::Path;

/// RGBA de 8 bits, linha a linha.
pub struct Imagem {
    pub larg: usize,
    pub alt: usize,
    pub rgba: Vec<u8>,
}

/// Recebe cada resultado intermediário: nome, valores e quantos.
type Ver<'a, T> = dyn FnMut(&str, &T, usize) -> Result<()> + 'a;

/// O texto do erro quando `andar` manda parar.
pub const CANCELADA: &str = "cancelada";

const LADO: usize = 512;
const PATCH: usize = 16;
const VIT: usize = 768;
const VIT_CABECAS: usize = 12;
const GRADE: usize = LADO / PATCH;
const FICHAS: usize = GRADE * GRADE + 1;
const DIM: usize = 1024;
const CABECAS: usize = 16;
const CAMADAS: usize = 16;
const PLANO: usize = 32;
const TRIPLANO: usize = 3 * PLANO * PLANO;
const CANAIS: usize = 40;
/// 3 × 40 completado até o múltiplo de 16 que o gemm da placa pede
const ENTRADA_MLP: usize = 128;
const RAIO: f32 = 0.87;
const NIVEL: f32 = 25.0;
const LOTE: usize = 1 << 16;

/// Quem acompanha: recebe a etapa e o progresso (0 a 1) e devolve `false` para parar.
pub type Andar<'a> = &'a mut dyn FnMut(&str, f32) -> bool;
/// Só para a conferência com o PyTorch: o nome e os valores de cada ponto da rede.
pub type Olhar<'a> = Option<&'a mut dyn FnMut(&str, &[f32])>;

/// Gera a malha (Y para cima, frente em +Z, cor sRGB). `placa` = `None`: na CPU.
pub fn gerar(ckpt: &Path, img: &Imagem, placa: Option<u32>, resolucao: usize, faces: Option<usize>, andar: Andar, olhar: Olhar) -> Result<Malha> {
    ensure!((32..=512).contains(&resolucao), "resolução de 32 a 512");
    let entrada = enquadrar(separar_objeto(img)?)?;
    let pesos = Ckpt::abrir(ckpt)?;
    match placa {
        #[cfg(feature = "cuda")]
        Some(i) => Rede { c: Placa::nova(i)?, pesos }.gerar(&entrada, resolucao, faces, andar, olhar),
        #[cfg(not(feature = "cuda"))]
        Some(_) => bail!("este build não usa placa de vídeo"),
        None => Rede { c: Cpu, pesos }.gerar(&entrada, resolucao, faces, andar, olhar),
    }
}

struct Rede<C: Conta> {
    c: C,
    pesos: Ckpt,
}

/// Os planos e a MLP, prontos para responder densidade e cor em qualquer ponto.
struct Campo<T> {
    planos: T,
    mlp: Vec<Linear<T>>,
}

impl<C: Conta> Rede<C> {
    fn t(&self, nome: &str, forma: &[usize]) -> Result<C::T> {
        self.c.subir(self.pesos.ler(nome, forma)?)
    }

    fn linear(&self, nome: &str, entrada: usize, saida: usize, vies: bool) -> Result<Linear<C::T>> {
        let b = if vies { Some(self.t(&format!("{nome}.bias"), &[saida])?) } else { None };
        Ok(Linear { w: self.t(&format!("{nome}.weight"), &[saida, entrada])?, b, entrada, saida })
    }

    /// Lê, usa e solta.
    fn passar(&self, x: &C::T, linhas: usize, nome: &str, entrada: usize, saida: usize, vies: bool) -> Result<C::T> {
        self.c.linear(x, linhas, &self.linear(nome, entrada, saida, vies)?)
    }

    fn normalizar(&self, x: &C::T, linhas: usize, nome: &str, n: usize, eps: f32) -> Result<C::T> {
        self.c.norma(x, linhas, n, &self.t(&format!("{nome}.weight"), &[n])?, &self.t(&format!("{nome}.bias"), &[n])?, eps)
    }

    fn gerar(&self, entrada: &[f32], resolucao: usize, faces: Option<usize>, andar: Andar, mut olhar: Olhar) -> Result<Malha> {
        let mut passo = |etapa: &str, p: f32| if andar(etapa, p) { Ok(()) } else { Err(anyhow::anyhow!(CANCELADA)) };
        let mut ver = |nome: &str, t: &C::T, n: usize| -> Result<()> {
            if let Some(o) = olhar.as_mut() {
                o(nome, &self.c.baixar(t, n)?);
            }
            Ok(())
        };
        passo("lendo a imagem", 0.02)?;
        let cond = self.vit(entrada, &mut |i| passo("entendendo a imagem", 0.02 + 0.18 * i), &mut ver)?;
        let fichas = self.triplano(&cond, &mut |i| passo("gerando a forma", 0.20 + 0.40 * i), &mut ver)?;
        drop(cond);
        let campo = self.campo(&fichas)?;
        ver("planos", &campo.planos, 3 * 4 * PLANO * PLANO * CANAIS)?;

        let r = resolucao;
        let escala = |i: f32| i / (r as f32 - 1.0) * 2.0 - 1.0;
        let mut dens = Vec::with_capacity(r * r * r);
        let mut pontos = Vec::with_capacity(LOTE);
        for i in 0..r * r * r {
            pontos.push([escala((i / (r * r)) as f32), escala((i / r % r) as f32), escala((i % r) as f32)]);
            if pontos.len() == LOTE || i + 1 == r * r * r {
                passo("extraindo a malha", 0.60 + 0.28 * i as f32 / (r * r * r) as f32)?;
                dens.extend(self.consultar(&campo, &pontos)?.iter().map(|v| (v[0] - 1.0).exp()));
                pontos.clear();
            }
        }
        if let Some(o) = olhar.as_mut() {
            o("densidade", &dens);
        }
        passo("montando a malha", 0.88)?;
        let mut m = malha::cubos(&dens, r, NIVEL);
        drop(dens);
        if m.faces.is_empty() {
            bail!("o modelo não encontrou um objeto na imagem");
        }
        // a frente e as costas saem da ordem dos eixos: se o volume der negativo, vira tudo
        if m.volume() < 0.0 {
            m.inverter();
        }
        if let Some(f) = faces {
            passo("simplificando a malha", 0.90)?;
            m.simplificar(f);
        }
        passo("pintando a malha", 0.93)?;
        for p in &mut m.pontos {
            *p = p.map(escala);
        }
        for lote in m.pontos.chunks(LOTE) {
            m.cores.extend(self.consultar(&campo, lote)?.iter().map(|v| [v[1], v[2], v[3]].map(|x| 1.0 / (1.0 + (-x).exp()))));
        }
        // no TripoSR, Z é para cima e a frente (o lado da foto) é +X; no glTF, Y é para cima e a frente é +Z
        for p in &mut m.pontos {
            *p = [p[1] * RAIO, p[2] * RAIO, p[0] * RAIO];
        }
        Ok(m)
    }

    fn vit(&self, img: &[f32], passo: &mut dyn FnMut(f32) -> Result<()>, ver: &mut Ver<'_, C::T>) -> Result<C::T> {
        const P: &str = "image_tokenizer.model";
        // cada quadrado de 16 × 16 × 3 em linha: a convolução vira uma linear
        let mut quadros = vec![0f32; (FICHAS - 1) * VIT];
        let (media, desvio) = ([0.485, 0.456, 0.406], [0.229, 0.224, 0.225]);
        for (q, s) in quadros.as_chunks_mut::<VIT>().0.iter_mut().enumerate() {
            let (qy, qx) = (q / GRADE * PATCH, q % GRADE * PATCH);
            for (i, s) in s.iter_mut().enumerate() {
                let (c, y, x) = (i / (PATCH * PATCH), qy + i / PATCH % PATCH, qx + i % PATCH);
                *s = (img[(y * LADO + x) * 3 + c] - media[c]) / desvio[c];
            }
        }
        let conv = self.pesos.ler(&format!("{P}.embeddings.patch_embeddings.projection.weight"), &[VIT, 3, PATCH, PATCH])?;
        let vies = self.t(&format!("{P}.embeddings.patch_embeddings.projection.bias"), &[VIT])?;
        let q = self.c.linear(&self.c.subir(quadros)?, FICHAS - 1, &Linear { w: self.c.subir(conv)?, b: Some(vies), entrada: VIT, saida: VIT })?;
        let mut x = self.pesos.ler(&format!("{P}.embeddings.cls_token"), &[1, 1, VIT])?;
        x.extend(self.c.baixar(&q, (FICHAS - 1) * VIT)?);
        drop(q);
        let pos = posicoes(&self.pesos.ler(&format!("{P}.embeddings.position_embeddings"), &[1, 197, VIT])?);
        x.iter_mut().zip(&pos).for_each(|(x, p)| *x += p);
        let mut x = self.c.subir(x)?;
        ver("vit.entrada", &x, FICHAS * VIT)?;
        for i in 0..12 {
            passo(i as f32 / 12.0)?;
            let l = format!("{P}.encoder.layer.{i}");
            let n = self.normalizar(&x, FICHAS, &format!("{l}.layernorm_before"), VIT, 1e-12)?;
            let [q, k, v] = ["query", "key", "value"].map(|m| self.passar(&n, FICHAS, &format!("{l}.attention.attention.{m}"), VIT, VIT, true));
            let a = self.c.atencao(&q?, &k?, &v?, FICHAS, FICHAS, VIT_CABECAS, VIT / VIT_CABECAS)?;
            let a = self.passar(&a, FICHAS, &format!("{l}.attention.output.dense"), VIT, VIT, true)?;
            x = self.c.somar(a, &x, FICHAS, VIT)?;
            let n = self.normalizar(&x, FICHAS, &format!("{l}.layernorm_after"), VIT, 1e-12)?;
            let h = self.c.gelu(self.passar(&n, FICHAS, &format!("{l}.intermediate.dense"), VIT, 4 * VIT, true)?, FICHAS * 4 * VIT)?;
            x = self.c.somar(self.passar(&h, FICHAS, &format!("{l}.output.dense"), 4 * VIT, VIT, true)?, &x, FICHAS, VIT)?;
            ver(&format!("vit.{i}"), &x, FICHAS * VIT)?;
        }
        let x = self.normalizar(&x, FICHAS, &format!("{P}.layernorm"), VIT, 1e-12)?;
        ver("vit.saida", &x, FICHAS * VIT)?;
        Ok(x)
    }

    /// As fichas do triplano `[3·32·32][1024]`, na RAM.
    fn triplano(&self, cond: &C::T, passo: &mut dyn FnMut(f32) -> Result<()>, ver: &mut Ver<'_, C::T>) -> Result<Vec<f32>> {
        // `[plano][canal][y][x]` → uma linha por ficha
        let emb = self.pesos.ler("tokenizer.embeddings", &[3, DIM, PLANO, PLANO])?;
        let area = PLANO * PLANO;
        let mut fichas = vec![0f32; TRIPLANO * DIM];
        for (t, f) in fichas.as_chunks_mut::<DIM>().0.iter_mut().enumerate() {
            for (c, f) in f.iter_mut().enumerate() {
                *f = emb[(t / area * DIM + c) * area + t % area];
            }
        }
        drop(emb);
        let (gw, gb) = (self.pesos.ler("backbone.norm.weight", &[DIM])?, self.pesos.ler("backbone.norm.bias", &[DIM])?);
        let mut x = self.c.subir(norma_de_grupo(&fichas, &gw, &gb))?;
        x = self.passar(&x, TRIPLANO, "backbone.proj_in", DIM, DIM, true)?;
        ver("triplano.entrada", &x, TRIPLANO * DIM)?;
        for i in 0..CAMADAS {
            passo(i as f32 / CAMADAS as f32)?;
            let l = format!("backbone.transformer_blocks.{i}");
            for (norma, atencao, fonte, n_fonte, d_fonte) in [("norm1", "attn1", None, TRIPLANO, DIM), ("norm2", "attn2", Some(cond), FICHAS, VIT)] {
                let n = self.normalizar(&x, TRIPLANO, &format!("{l}.{norma}"), DIM, 1e-5)?;
                let f = fonte.unwrap_or(&n);
                let q = self.passar(&n, TRIPLANO, &format!("{l}.{atencao}.to_q"), DIM, DIM, false)?;
                let k = self.passar(f, n_fonte, &format!("{l}.{atencao}.to_k"), d_fonte, DIM, false)?;
                let v = self.passar(f, n_fonte, &format!("{l}.{atencao}.to_v"), d_fonte, DIM, false)?;
                drop(n);
                let a = self.c.atencao(&q, &k, &v, TRIPLANO, n_fonte, CABECAS, DIM / CABECAS)?;
                drop((q, k, v));
                x = self.c.somar(self.passar(&a, TRIPLANO, &format!("{l}.{atencao}.to_out.0"), DIM, DIM, true)?, &x, TRIPLANO, DIM)?;
            }
            let n = self.normalizar(&x, TRIPLANO, &format!("{l}.norm3"), DIM, 1e-5)?;
            let h = self.passar(&n, TRIPLANO, &format!("{l}.ff.net.0.proj"), DIM, 8 * DIM, true)?;
            drop(n);
            let h = self.c.geglu(&h, TRIPLANO, 4 * DIM)?;
            x = self.c.somar(self.passar(&h, TRIPLANO, &format!("{l}.ff.net.2"), 4 * DIM, DIM, true)?, &x, TRIPLANO, DIM)?;
            ver(&format!("triplano.{i}"), &x, TRIPLANO * DIM)?;
        }
        let x = self.passar(&x, TRIPLANO, "backbone.proj_out", DIM, DIM, true)?;
        let mut s = self.c.baixar(&x, TRIPLANO * DIM)?;
        s.iter_mut().zip(&fichas).for_each(|(s, f)| *s += f);
        Ok(s)
    }

    /// Dobra o lado dos planos (convolução transposta 2 × 2, passo 2) e lê a MLP.
    fn campo(&self, fichas: &[f32]) -> Result<Campo<C::T>> {
        let w = self.pesos.ler("post_processor.upsample.weight", &[DIM, CANAIS, 2, 2])?;
        let b = self.pesos.ler("post_processor.upsample.bias", &[CANAIS])?;
        // como o passo é igual ao núcleo, cada ficha vira 2 × 2 pontos sozinha: uma linear de 1024 para 160
        let saida = CANAIS * 4;
        let wt: Vec<f32> = (0..saida * DIM).map(|i| w[i % DIM * saida + i / DIM]).collect();
        let l = Linear { w: wt, b: Some((0..saida).map(|i| b[i / 4]).collect()), entrada: DIM, saida };
        let y = Cpu.linear(&fichas.to_vec(), TRIPLANO, &l)?;
        let lado = 2 * PLANO;
        let mut planos = vec![0f32; 3 * lado * lado * CANAIS];
        for (t, y) in y.chunks_exact(saida).enumerate() {
            let (p, py, px) = (t / (PLANO * PLANO), t / PLANO % PLANO, t % PLANO);
            for (i, v) in y.iter().enumerate() {
                let (c, a, b) = (i / 4, i / 2 % 2, i % 2);
                planos[((p * lado + 2 * py + a) * lado + 2 * px + b) * CANAIS + c] = *v;
            }
        }
        let mut mlp = Vec::new();
        for i in 0..10 {
            let nome = format!("decoder.layers.{}", 2 * i);
            mlp.push(if i == 0 {
                let w = self.pesos.ler(&format!("{nome}.weight"), &[64, 3 * CANAIS])?;
                let mut cheio = vec![0f32; 64 * ENTRADA_MLP];
                for (c, w) in cheio.as_chunks_mut::<ENTRADA_MLP>().0.iter_mut().zip(w.as_chunks::<{ 3 * CANAIS }>().0) {
                    c[..3 * CANAIS].copy_from_slice(w);
                }
                Linear { w: self.c.subir(cheio)?, b: Some(self.t(&format!("{nome}.bias"), &[64])?), entrada: ENTRADA_MLP, saida: 64 }
            } else {
                self.linear(&nome, 64, if i == 9 { 4 } else { 64 }, true)?
            });
        }
        Ok(Campo { planos: self.c.subir(planos)?, mlp })
    }

    /// `[densidade, r, g, b]` antes das ativações, em pontos de −1 a 1.
    fn consultar(&self, campo: &Campo<C::T>, pontos: &[[f32; 3]]) -> Result<Vec<[f32; 4]>> {
        let n = pontos.len();
        let mut x = self.c.amostrar(&campo.planos, pontos, 2 * PLANO, CANAIS, ENTRADA_MLP)?;
        for (i, l) in campo.mlp.iter().enumerate() {
            x = self.c.linear(&x, n, l)?;
            if i < 9 {
                x = self.c.silu(x, n * l.saida)?;
            }
        }
        Ok(self.c.baixar(&x, n * 4)?.as_chunks::<4>().0.to_vec())
    }
}

/// GroupNorm(32) das fichas (`[ficha][canal]`): cada grupo de 32 canais, em todas as fichas.
fn norma_de_grupo(x: &[f32], w: &[f32], b: &[f32]) -> Vec<f32> {
    const G: usize = DIM / 32;
    let n = (TRIPLANO * G) as f64;
    let mut y = vec![0f32; x.len()];
    for g in 0..32 {
        let canais = g * G..(g + 1) * G;
        let soma = |f: &dyn Fn(f64) -> f64| x.as_chunks::<DIM>().0.iter().flat_map(|l| &l[canais.clone()]).map(|&v| f(f64::from(v))).sum::<f64>() / n;
        let m = soma(&|v| v);
        let inv = 1.0 / (soma(&|v| (v - m) * (v - m)) + 1e-6).sqrt();
        for (y, x) in y.as_chunks_mut::<DIM>().0.iter_mut().zip(x.as_chunks::<DIM>().0) {
            for c in canais.clone() {
                y[c] = w[c] * ((f64::from(x[c]) - m) * inv) as f32 + b[c];
            }
        }
    }
    y
}

/// As posições aprendidas em 14 × 14 levadas a 32 × 32, com a bicúbica do PyTorch (a = −0,75) e a escala do
/// transformers 4.35, o da referência oficial: (32 + 0,1) / 14.
fn posicoes(p: &[f32]) -> Vec<f32> {
    const N: usize = 14;
    let passo = N as f64 / (GRADE as f64 + 0.1);
    let eixo: Vec<[(usize, f32); 4]> = (0..GRADE)
        .map(|i| {
            let x = (i as f64 + 0.5) * passo - 0.5;
            let (b, t) = (x.floor(), x - x.floor());
            let a = -0.75f64;
            let perto = |d: f64| ((a + 2.0) * d - (a + 3.0)) * d * d + 1.0;
            let longe = |d: f64| ((a * d - 5.0 * a) * d + 8.0 * a) * d - 4.0 * a;
            let w = [longe(t + 1.0), perto(t), perto(1.0 - t), longe(2.0 - t)];
            std::array::from_fn(|j| ((b as i64 - 1 + j as i64).clamp(0, N as i64 - 1) as usize, w[j] as f32))
        })
        .collect();
    let mut r = p[..VIT].to_vec();
    for y in &eixo {
        for x in &eixo {
            let base = r.len();
            r.resize(base + VIT, 0.0);
            for (iy, wy) in y {
                for (ix, wx) in x {
                    let o = &p[(1 + iy * N + ix) * VIT..][..VIT];
                    r[base..].iter_mut().zip(o).for_each(|(r, o)| *r += wy * wx * o);
                }
            }
        }
    }
    r
}

/// O objeto opaco sobre fundo transparente. Imagem sem transparência: tira o fundo a partir das bordas, se for liso.
fn separar_objeto(img: &Imagem) -> Result<Imagem> {
    let (l, a) = (img.larg, img.alt);
    ensure!(l > 0 && a > 0 && img.rgba.len() == l * a * 4, "imagem inválida");
    let mut px = img.rgba.clone();
    if px.as_chunks::<4>().0.iter().filter(|p| p[3] < 250).count() * 100 > l * a {
        return Ok(Imagem { larg: l, alt: a, rgba: px });
    }
    let borda: Vec<usize> = (0..l).flat_map(|x| [x, (a - 1) * l + x]).chain((0..a).flat_map(|y| [y * l, y * l + l - 1])).collect();
    let cor: [i32; 3] = std::array::from_fn(|c| {
        let mut v: Vec<u8> = borda.iter().map(|i| px[i * 4 + c]).collect();
        v.sort_unstable();
        i32::from(v[v.len() / 2])
    });
    let parecido = |px: &[u8], i: usize| (0..3).all(|c| (i32::from(px[i * 4 + c]) - cor[c]).abs() <= 28);
    if borda.iter().filter(|&&i| !parecido(&px, i)).count() * 10 > borda.len() {
        bail!("o fundo da imagem não é liso: use um PNG com fundo transparente, ou uma foto com fundo de uma cor só");
    }
    px.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p[3] = 255);
    let mut pilha = borda;
    while let Some(i) = pilha.pop() {
        if px[i * 4 + 3] == 0 || !parecido(&px, i) {
            continue;
        }
        px[i * 4 + 3] = 0;
        let (x, y) = (i % l, i / l);
        pilha.extend([(x > 0).then(|| i - 1), (x + 1 < l).then_some(i + 1), (y > 0).then(|| i - l), (y + 1 < a).then_some(i + l)].into_iter().flatten());
    }
    Ok(Imagem { larg: l, alt: a, rgba: px })
}

/// O objeto centrado num quadrado, ocupando 85% do lado, sobre cinza (como o modelo foi treinado), em 512 × 512 RGB.
fn enquadrar(img: Imagem) -> Result<Vec<f32>> {
    let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
    for (i, p) in img.rgba.as_chunks::<4>().0.iter().enumerate() {
        if p[3] > 0 {
            let (x, y) = (i % img.larg, i / img.larg);
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
    }
    ensure!(x0 != usize::MAX, "a imagem não tem nenhum objeto: ela é toda transparente ou toda da cor do fundo");
    let (l, a) = (x1 - x0 + 1, y1 - y0 + 1);
    let lado = ((l.max(a) as f64 / 0.85) as usize).max(1);
    let (dx, dy) = ((lado - l) / 2, (lado - a) / 2);
    let mut q = vec![(0.5f32 * 255.0).floor() / 255.0; lado * lado * 3];
    for y in 0..a {
        for x in 0..l {
            let p = &img.rgba[((y0 + y) * img.larg + x0 + x) * 4..][..4];
            let t = f32::from(p[3]) / 255.0;
            for c in 0..3 {
                q[((dy + y) * lado + dx + x) * 3 + c] = ((f32::from(p[c]) / 255.0 * t + (1.0 - t) * 0.5) * 255.0).floor() / 255.0;
            }
        }
    }
    // o `interpolate(bilinear, antialias=True)` do PyTorch: triângulo que se alarga ao reduzir, um eixo por vez
    let escala = lado as f64 / LADO as f64;
    let raio = escala.max(1.0);
    let pesos: Vec<(usize, Vec<f32>)> = (0..LADO)
        .map(|i| {
            let c = (i as f64 + 0.5) * escala;
            let ini = ((c - raio + 0.5) as i64).max(0) as usize;
            let fim = ((c + raio + 0.5) as usize).min(lado);
            let w: Vec<f64> = (ini..fim).map(|x| (1.0 - ((x as f64 + 0.5 - c) / raio).abs()).max(0.0)).collect();
            let s: f64 = w.iter().sum();
            (ini, w.iter().map(|v| (v / s) as f32).collect())
        })
        .collect();
    let mut meio = vec![0f32; lado * LADO * 3];
    for y in 0..lado {
        for (x, (ini, w)) in pesos.iter().enumerate() {
            for c in 0..3 {
                meio[(y * LADO + x) * 3 + c] = w.iter().enumerate().map(|(j, w)| w * q[(y * lado + ini + j) * 3 + c]).sum();
            }
        }
    }
    let mut s = vec![0f32; LADO * LADO * 3];
    for (y, (ini, w)) in pesos.iter().enumerate() {
        for (j, w) in w.iter().enumerate() {
            let linha = &meio[(ini + j) * LADO * 3..][..LADO * 3];
            s[y * LADO * 3..][..LADO * 3].iter_mut().zip(linha).for_each(|(s, v)| *s += w * v);
        }
    }
    Ok(s)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn quadrado(fundo: [u8; 4]) -> Imagem {
        let rgba = (0..100 * 100).flat_map(|i| if (30..70).contains(&(i % 100)) && (20..80).contains(&(i / 100)) { [200, 30, 30, 255] } else { fundo }).collect();
        Imagem { larg: 100, alt: 100, rgba }
    }

    #[test]
    fn separa_o_fundo_liso_e_recusa_o_resto() {
        for f in [[255, 255, 255, 255], [0, 0, 0, 0]] {
            let r = separar_objeto(&quadrado(f)).unwrap();
            assert_eq!(r.rgba.as_chunks::<4>().0.iter().filter(|p| p[3] == 255).count(), 40 * 60);
        }
        let ruido = Imagem { larg: 64, alt: 64, rgba: (0..64 * 64 * 4).map(|i| if i % 4 == 3 { 255 } else { (i * 97 % 251) as u8 }).collect() };
        assert!(separar_objeto(&ruido).err().unwrap().to_string().contains("não é liso"));
        assert!(enquadrar(Imagem { larg: 64, alt: 64, rgba: vec![0; 64 * 64 * 4] }).is_err());
        let q = enquadrar(separar_objeto(&quadrado([255; 4])).unwrap()).unwrap();
        assert!((q[0] - 0.498).abs() < 0.01 && q[(256 * LADO + 256) * 3] > 0.7, "cinza na borda, objeto no meio");
    }

    /// Cada conta da placa contra a da CPU (sem placa NVIDIA, nada a conferir).
    #[test]
    #[cfg(feature = "cuda")]
    fn placa_igual_a_cpu() {
        let Some(p) = crate::placas().first().and_then(|p| Placa::nova(p.indice).ok()) else { return };
        let v = |n: usize, s: u32| -> Vec<f32> { (0..n).map(|i| ((i as u32).wrapping_mul(2654435761).wrapping_add(s) >> 8) as f32 / (1 << 23) as f32 - 1.0).collect() };
        let igual = |a: Vec<f32>, b: Vec<f32>, nome: &str| {
            let e = a.iter().zip(&b).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
            assert!(a.len() == b.len() && e < 2e-5, "{nome}: {e}");
        };
        let s = |x: Vec<f32>| p.subir(x).unwrap();
        let (n, e, d) = (70, 128, 64);
        let x = v(n * e, 1);
        let lin = |w: u32| Linear { w: v(e * d, w).iter().map(|v| v * 0.05).collect::<Vec<_>>(), b: Some(v(d, 3)), entrada: e, saida: d };
        let lp = |l: &Linear<Vec<f32>>| Linear { w: s(l.w.clone()), b: l.b.clone().map(s), entrada: e, saida: d };
        let l = lin(2);
        igual(Cpu.linear(&x, n, &l).unwrap(), p.baixar(&p.linear(&s(x.clone()), n, &lp(&l)).unwrap(), n * d).unwrap(), "linear");
        let (w, b) = (v(e, 4), v(e, 5));
        igual(Cpu.norma(&x, n, e, &w, &b, 1e-5).unwrap(), p.baixar(&p.norma(&s(x.clone()), n, e, &s(w.clone()), &s(b.clone()), 1e-5).unwrap(), n * e).unwrap(), "norma");
        let (k, vv) = (v(50 * e, 6), v(50 * e, 7));
        let (a, g) = (Cpu.atencao(&x, &k, &vv, n, 50, 2, 64).unwrap(), p.atencao(&s(x.clone()), &s(k.clone()), &s(vv.clone()), n, 50, 2, 64).unwrap());
        igual(a, p.baixar(&g, n * e).unwrap(), "atenção");
        igual(Cpu.geglu(&x, n, 64).unwrap(), p.baixar(&p.geglu(&s(x.clone()), n, 64).unwrap(), n * 64).unwrap(), "geglu");
        igual(Cpu.gelu(x.clone(), 0).unwrap(), p.baixar(&p.gelu(s(x.clone()), n * e).unwrap(), n * e).unwrap(), "gelu");
        igual(Cpu.silu(x.clone(), 0).unwrap(), p.baixar(&p.silu(s(x.clone()), n * e).unwrap(), n * e).unwrap(), "silu");
        let planos = v(3 * 16 * 16 * 40, 8);
        let pontos: Vec<[f32; 3]> = v(300, 9).as_chunks::<3>().0.to_vec();
        igual(Cpu.amostrar(&planos, &pontos, 16, 40, 128).unwrap(), p.baixar(&p.amostrar(&s(planos.clone()), &pontos, 16, 40, 128).unwrap(), 100 * 128).unwrap(), "planos");
    }
}
