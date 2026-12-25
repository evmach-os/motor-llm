//! Mídia (imagem, quadros) para os modelos que enxergam.
//!
//! Uma imagem do contrato (PNG/JPEG/WebP/BMP/GIF, ou pixels crus BGRA/RGBA/RGB — o BGRA é o que a memória
//! compartilhada do modbridge entrega) vira `Midia`: RGB8, o orçamento de tokens e a identidade (hash). Na
//! primeira vez que a imagem entra num prompt, a torre de visão do modelo a transforma em vetores, que ficam
//! guardados nela: a mesma imagem não passa duas vezes pela torre.
//!
//! No prompt, cada `<|image|>` do template vira `boi + imagem × N + eoi`; as N posições de imagem têm como
//! identidade (para o reaproveitamento do KV) o hash da mídia + o índice — duas imagens diferentes nunca se
//! confundem, a mesma imagem no mesmo lugar é reaproveitada.

use crate::contexto::Contexto;
use crate::saida::Falha;
use crate::sessao::Prompt;
use motor::comum::{Calculo, Entrada, Estado, Observador};
use protocolo::externo as ex;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, OnceLock};

/// Este build transforma imagem em tokens para o modelo (Gemma 4 com a torre de visão).
pub const IMAGEM_DISPONIVEL: bool = true;

/// Orçamento padrão de tokens por imagem (o do processador oficial).
pub const ORCAMENTO_PADRAO: u32 = 280;
const ORCAMENTOS: [u32; 5] = [70, 140, 280, 560, 1120];
/// Maior imagem aceita (lado), antes de qualquer redimensionamento.
const LADO_MAXIMO: u32 = 8192;

pub struct Midia {
    /// identidade (hash dos pixels + tamanho + orçamento)
    pub hash: u64,
    pub largura: u32,
    pub altura: u32,
    /// RGB8, `largura × altura × 3`
    pub rgb: Vec<u8>,
    pub orcamento_tokens: u32,
    /// a saída da torre de visão já projetada (`[soft, hidden]`), calculada uma vez
    pub embeddings: OnceLock<Arc<Vec<f32>>>,
}

/// Quantas imagens codificadas cada modelo guarda (a mesma imagem de novo não passa pela torre).
const CACHE_VISAO: usize = 64;

fn invalida(m: impl Into<String>) -> Falha {
    Falha::nova(ex::CodigoErro::MidiaInvalida, m)
}

/// Imagem do contrato → `Midia` (decodificada e convertida para RGB).
pub fn preparar(img: &ex::Imagem) -> Result<Arc<Midia>, Falha> {
    let orcamento = if img.orcamento_tokens == 0 { ORCAMENTO_PADRAO } else { img.orcamento_tokens };
    if !ORCAMENTOS.contains(&orcamento) {
        return Err(Falha::nova(ex::CodigoErro::PedidoInvalido, format!("orçamento de tokens {orcamento}: use 70, 140, 280, 560 ou 1120")));
    }
    let (largura, altura, rgb) = match &img.dados {
        None => return Err(invalida("imagem vazia")),
        Some(ex::imagem::Dados::Codificada(b)) => {
            let d = image::load_from_memory(b).map_err(|e| invalida(format!("a imagem não abre ({e}); formatos: PNG, JPEG, WebP, BMP, GIF")))?;
            let r = d.to_rgb8();
            (r.width(), r.height(), r.into_raw())
        }
        Some(ex::imagem::Dados::Pixels(p)) => {
            let bpp = match ex::FormatoPixel::try_from(p.formato).unwrap_or(ex::FormatoPixel::Desconhecido) {
                ex::FormatoPixel::Rgba8 | ex::FormatoPixel::Bgra8 => 4,
                ex::FormatoPixel::Rgb8 => 3,
                ex::FormatoPixel::Desconhecido => return Err(invalida("formato de pixel desconhecido (RGBA8, BGRA8 ou RGB8)")),
            };
            let (w, h) = (p.largura as usize, p.altura as usize);
            let passo = if p.passo == 0 { w * bpp } else { p.passo as usize };
            if w == 0 || h == 0 || passo < w * bpp || p.dados.len() < passo * (h - 1) + w * bpp {
                return Err(invalida(format!("pixels: {} bytes não cabem em {w}×{h} com passo {passo}", p.dados.len())));
            }
            let bgr = p.formato == ex::FormatoPixel::Bgra8 as i32;
            let mut rgb = Vec::with_capacity(w * h * 3);
            for y in 0..h {
                let linha = &p.dados[y * passo..y * passo + w * bpp];
                for px in linha.chunks_exact(bpp) {
                    if bgr {
                        rgb.extend_from_slice(&[px[2], px[1], px[0]]);
                    } else {
                        rgb.extend_from_slice(&px[..3]);
                    }
                }
            }
            (w as u32, h as u32, rgb)
        }
    };
    if largura == 0 || altura == 0 || largura > LADO_MAXIMO || altura > LADO_MAXIMO {
        return Err(invalida(format!("imagem {largura}×{altura}: lados de 1 a {LADO_MAXIMO} px")));
    }
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (largura, altura, orcamento).hash(&mut h);
    rgb.hash(&mut h);
    Ok(Arc::new(Midia { hash: h.finish(), largura, altura, rgb, orcamento_tokens: orcamento, embeddings: OnceLock::new() }))
}

/// Identidade da posição `k` de uma mídia no KV: bit alto ligado (nunca colide com id de token).
fn chave_midia(hash: u64, k: usize) -> u64 {
    (hash.rotate_left((k % 64) as u32) ^ (k as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)) | (1 << 63)
}

/// O instante de um quadro como o processador oficial escreve: `mm:ss`.
pub fn instante(t_ms: f64) -> String {
    let s = (t_ms / 1000.0).max(0.0) as u64;
    format!("{:02}:{:02}", s / 60, s % 60)
}

/// Texto do template → tokens. Cada `<|image|>` vira `boi + imagem × N + eoi` (N pelo tamanho da imagem); cada
/// `<|video|>` (um quadro) vira `mm:ss boi + video × N + eoi`, separado do quadro anterior por espaço — o
/// formato do processador oficial para vídeo. `midias`: na ordem do template, com o instante dos quadros.
pub fn expandir(ctx: &Contexto, texto: String, midias: Vec<(Arc<Midia>, Option<f64>)>) -> anyhow::Result<Prompt> {
    let (mut ids, mut chaves, mut lista) = (Vec::new(), Vec::new(), Vec::new());
    let mut fila = midias.into_iter();
    let mut resto = texto.as_str();
    let mut quadro_antes = false;
    loop {
        let prox = ["<|image|>", "<|video|>"].into_iter().filter_map(|m| resto.find(m).map(|i| (i, m))).min_by_key(|(i, _)| *i);
        let antes = prox.map_or(resto, |(i, _)| &resto[..i]);
        let mut trecho = antes.to_string();
        let midia = match prox {
            None => None,
            Some((_, marca)) => {
                let (m, t) = fila.next().ok_or_else(|| anyhow::anyhow!("o template tem mais lugares de mídia do que mídias"))?;
                if (marca == "<|video|>") != t.is_some() {
                    anyhow::bail!("o template pôs {marca} no lugar de {}", if t.is_some() { "um quadro" } else { "uma imagem" });
                }
                if let Some(t) = t {
                    if quadro_antes && antes.is_empty() {
                        trecho.push(' ');
                    }
                    trecho.push_str(&instante(t));
                    trecho.push(' ');
                }
                Some((m, t.is_some()))
            }
        };
        // o texto antes da mídia (com o instante do quadro) é tokenizado inteiro, como no oficial
        if !trecho.is_empty() {
            let t = ctx.tokenizar(&trecho)?;
            chaves.extend(t.iter().map(|&x| u64::from(x)));
            ids.extend(t);
        }
        let (Some((m, quadro)), Some((i, marca))) = (midia, prox) else { break };
        let visao = ctx.modelo.visao().ok_or_else(|| anyhow::anyhow!("este modelo não enxerga"))?;
        let tk = visao.tokens();
        let n = visao.soft_tokens(m.largura as usize, m.altura as usize, m.orcamento_tokens as usize)?;
        ids.push(tk.inicio);
        chaves.push(u64::from(tk.inicio));
        lista.push((ids.len(), n, m.clone()));
        let lugar = if quadro { tk.video } else { tk.imagem };
        for k in 0..n {
            ids.push(lugar);
            chaves.push(chave_midia(m.hash, k));
        }
        ids.push(tk.fim);
        chaves.push(u64::from(tk.fim));
        quadro_antes = quadro;
        resto = &resto[i + marca.len()..];
    }
    if fila.next().is_some() {
        anyhow::bail!("há mais mídias do que lugares de mídia no template");
    }
    Ok(Prompt { texto, ids, chaves, midias: lista })
}

/// Passa pela torre de visão as mídias do prompt que ainda não passaram (uma vez por imagem).
pub fn preparar_midias(ctx: &Contexto, prompt: &Prompt) -> Result<(), Falha> {
    for (_, n, m) in &prompt.midias {
        if m.embeddings.get().is_some() {
            continue;
        }
        // a mesma imagem (mesma identidade) já passou pela torre deste modelo?
        if let Some(v) = ctx.cache_visao.lock().unwrap().iter().find(|(h, _)| *h == m.hash).map(|(_, v)| v.clone()) {
            let _ = m.embeddings.set(v);
            continue;
        }
        let visao = ctx.modelo.visao().ok_or_else(|| Falha::nova(ex::CodigoErro::SemSuporteAMidia, "este modelo não enxerga"))?;
        let v = visao
            .codificar(ctx.calc.as_ref(), &m.rgb, m.largura as usize, m.altura as usize, m.orcamento_tokens as usize)
            .map_err(|e| Falha::nova(ex::CodigoErro::MidiaInvalida, format!("a imagem não passou pela visão: {e:#}")))?;
        if v.len() != n * ctx.modelo.hidden() {
            return Err(Falha::interna(format!("a visão devolveu {} vetores para {n} posições", v.len() / ctx.modelo.hidden())));
        }
        let v = Arc::new(v);
        {
            let mut c = ctx.cache_visao.lock().unwrap();
            if c.len() >= CACHE_VISAO {
                c.pop_front();
            }
            c.push_back((m.hash, v.clone()));
        }
        let _ = m.embeddings.set(v);
    }
    Ok(())
}

/// As entradas das posições `[ini, fim)`: tokens, ou os vetores da mídia nas posições de imagem.
fn entradas<'a>(ctx: &Contexto, prompt: &'a Prompt, ini: usize, fim: usize) -> Vec<Entrada<'a>> {
    let h = ctx.modelo.hidden();
    (ini..fim)
        .map(|p| {
            for (inicio, n, m) in &prompt.midias {
                if p >= *inicio && p < inicio + n {
                    let v = m.embeddings.get().expect("mídia preparada antes do prefill");
                    let k = p - inicio;
                    return Entrada::Vetor(&v[k * h..(k + 1) * h]);
                }
            }
            Entrada::Token(prompt.ids[p])
        })
        .collect()
}

/// Passa pelo modelo as posições `[ini, prompt.ids.len())` de uma vez (com observador, para a depuração).
pub fn alimentar(ctx: &Contexto, calc: &dyn Calculo, prompt: &Prompt, ini: usize, estado: &mut Estado, obs: Option<&mut dyn Observador>) -> Vec<f32> {
    if prompt.midias.is_empty() {
        return ctx.modelo.forward(calc, &prompt.ids[ini..], estado, obs);
    }
    ctx.modelo.forward_entradas(calc, &entradas(ctx, prompt, ini, prompt.ids.len()), estado, obs)
}

/// Passa pelo modelo as posições `[ini, fim)` do prompt; devolve os logits da última.
pub fn alimentar_faixa(ctx: &Contexto, calc: &dyn Calculo, prompt: &Prompt, ini: usize, fim: usize, estado: &mut Estado) -> Vec<f32> {
    if !prompt.midias.iter().any(|(i, n, _)| *i < fim && i + n > ini) {
        return ctx.modelo.forward(calc, &prompt.ids[ini..fim], estado, None);
    }
    ctx.modelo.forward_entradas(calc, &entradas(ctx, prompt, ini, fim), estado, None)
}
