//! A torre de VISÃO do Gemma 4 (`modeling_gemma4.py`: `Gemma4VisionModel` + `Gemma4MultimodalEmbedder`):
//!
//! patches (16 × 16 × 3, em [0, 1]) → `2·(p − 0,5)` → `input_proj` + embedding de posição (x e y, somados)
//! → 16 camadas (normas antes e depois, atenção BIDIRECIONAL com q/k/v normados e RoPE 2D "axial", MLP
//! GELU-tanh; todas as lineares com recorte de entrada e saída) → média de blocos 3 × 3 de patches pela
//! posição → × √768 → RMSNorm sem peso → projeção para o hidden do texto (1536).
//!
//! As lineares passam pelo `Calculo` (na GPU, gemm); a atenção cheia vai à placa quando há placa.

use crate::comum::*;
use crate::imagem;
use crate::ops;
use crate::pesos::Pesos;
use anyhow::{Result, bail};
use rayon::prelude::*;

/// `Gemma4ClippableLinear`: recorta a entrada e a saída nos limites gravados no checkpoint.
struct LinearRecortada {
    l: Linear,
    entrada: (f32, f32),
    saida: (f32, f32),
}

impl LinearRecortada {
    fn carregar(p: &Pesos, prefixo: &str) -> Result<Self> {
        let lim = |n: &str, padrao: f32| -> Result<f32> { if p.existe(&format!("{prefixo}.{n}")) { p.escalar(&format!("{prefixo}.{n}")) } else { Ok(padrao) } };
        Ok(Self {
            l: Linear::f32(p, &format!("{prefixo}.linear.weight"))?,
            entrada: (lim("input_min", f32::NEG_INFINITY)?, lim("input_max", f32::INFINITY)?),
            saida: (lim("output_min", f32::NEG_INFINITY)?, lim("output_max", f32::INFINITY)?),
        })
    }

    fn aplicar(&self, calc: &dyn Calculo, x: &[f32], t: usize) -> Vec<f32> {
        let xs: Vec<f32> = x.iter().map(|v| v.clamp(self.entrada.0, self.entrada.1)).collect();
        let mut y = calc.linear(&xs, t, &self.l);
        y.iter_mut().for_each(|v| *v = v.clamp(self.saida.0, self.saida.1));
        y
    }
}

struct CamadaVisao {
    q: LinearRecortada,
    k: LinearRecortada,
    v: LinearRecortada,
    o: LinearRecortada,
    q_norma: Vec<f32>,
    k_norma: Vec<f32>,
    gate: LinearRecortada,
    up: LinearRecortada,
    down: LinearRecortada,
    norma_entrada: Vec<f32>,
    norma_pos_atencao: Vec<f32>,
    norma_pre_ffn: Vec<f32>,
    norma_pos_ffn: Vec<f32>,
}

pub struct VisaoGemma4 {
    hidden: usize,
    cabecas: usize,
    d: usize,
    patch: usize,
    pooling: usize,
    eps: f32,
    entrada_proj: Linear,
    /// `[2][tamanho][hidden]` (x e y)
    posicao: Vec<f32>,
    tamanho_posicao: usize,
    inv_freq: Vec<f32>,
    camadas: Vec<CamadaVisao>,
    projecao: Linear,
    tokens: TokensImagem,
}

impl VisaoGemma4 {
    /// Lê a torre, se o checkpoint tem (o `-it` normal tem; o QAT "mobile", não).
    pub fn carregar(cfg: &serde_json::Value, p: &Pesos) -> Result<Option<Self>> {
        let base = "model.vision_tower";
        if !p.existe(&format!("{base}.patch_embedder.input_proj.weight")) {
            return Ok(None);
        }
        let v = &cfg["vision_config"];
        let num = |k: &str, padrao: usize| v[k].as_u64().map(|x| x as usize).unwrap_or(padrao);
        let (hidden, cabecas, camadas_n) = (num("hidden_size", 768), num("num_attention_heads", 12), num("num_hidden_layers", 16));
        let d = num("head_dim", hidden / cabecas);
        let theta = v["rope_parameters"]["rope_theta"].as_f64().unwrap_or(100.0);
        let eps = v["rms_norm_eps"].as_f64().unwrap_or(1e-6) as f32;
        if v["standardize"].as_bool().unwrap_or(false) {
            bail!("visão com `standardize` ainda não suportada");
        }
        let (_, tab) = p.bf16(&format!("{base}.patch_embedder.position_embedding_table"))?;
        let tamanho_posicao = num("position_embedding_size", 10240);
        // RoPE 2D: metade das dimensões gira com x, a outra com y; cada metade usa d/4 frequências
        let espacial = d / 2;
        let inv_freq: Vec<f32> = (0..espacial / 2).map(|j| (1.0 / theta.powf((2 * j) as f64 / espacial as f64)) as f32).collect();
        let mut camadas = Vec::with_capacity(camadas_n);
        for i in 0..camadas_n {
            let c = format!("{base}.encoder.layers.{i}");
            let a = format!("{c}.self_attn");
            camadas.push(CamadaVisao {
                q: LinearRecortada::carregar(p, &format!("{a}.q_proj"))?,
                k: LinearRecortada::carregar(p, &format!("{a}.k_proj"))?,
                v: LinearRecortada::carregar(p, &format!("{a}.v_proj"))?,
                o: LinearRecortada::carregar(p, &format!("{a}.o_proj"))?,
                q_norma: p.vetor(&format!("{a}.q_norm.weight"))?,
                k_norma: p.vetor(&format!("{a}.k_norm.weight"))?,
                gate: LinearRecortada::carregar(p, &format!("{c}.mlp.gate_proj"))?,
                up: LinearRecortada::carregar(p, &format!("{c}.mlp.up_proj"))?,
                down: LinearRecortada::carregar(p, &format!("{c}.mlp.down_proj"))?,
                norma_entrada: p.vetor(&format!("{c}.input_layernorm.weight"))?,
                norma_pos_atencao: p.vetor(&format!("{c}.post_attention_layernorm.weight"))?,
                norma_pre_ffn: p.vetor(&format!("{c}.pre_feedforward_layernorm.weight"))?,
                norma_pos_ffn: p.vetor(&format!("{c}.post_feedforward_layernorm.weight"))?,
            });
        }
        let id = |k: &str, padrao: u32| cfg[k].as_u64().map(|x| x as u32).unwrap_or(padrao);
        Ok(Some(Self {
            hidden,
            cabecas,
            d,
            patch: num("patch_size", 16),
            pooling: num("pooling_kernel_size", 3),
            eps,
            entrada_proj: Linear::f32(p, &format!("{base}.patch_embedder.input_proj.weight"))?,
            posicao: tab.into_iter().map(bf16_para_f32).collect(),
            tamanho_posicao,
            inv_freq,
            camadas,
            projecao: Linear::f32(p, "model.embed_vision.embedding_projection.weight")?,
            tokens: TokensImagem { inicio: id("boi_token_id", 255_999), imagem: id("image_token_id", 258_880), fim: id("eoi_token_id", 258_882), video: id("video_token_id", 258_884) },
        }))
    }

    /// Norma + RoPE 2D por cabeça, no lugar: `x [n, cabecas, d]`.
    fn norma_rope(&self, x: &mut [f32], peso: Option<&[f32]>, cs: &[f32], sn: &[f32]) {
        let (d, f) = (self.d, self.inv_freq.len());
        x.par_chunks_mut(self.cabecas * d).enumerate().for_each(|(t, linha)| {
            for cab in linha.chunks_mut(d) {
                let n = match peso {
                    Some(w) => ops::rmsnorm(cab, w, self.eps),
                    None => ops::rmsnorm(cab, &vec![1.0; d], self.eps),
                };
                cab.copy_from_slice(&n);
                if peso.is_none() {
                    continue; // v: só a norma
                }
                // duas metades (x, depois y); em cada uma, pares (i, i + f) com o ângulo da frequência i
                for (eixo, metade) in cab.chunks_mut(2 * f).enumerate() {
                    for i in 0..f {
                        let (c, s) = (cs[(t * 2 + eixo) * f + i], sn[(t * 2 + eixo) * f + i]);
                        let (a, b) = (metade[i], metade[i + f]);
                        metade[i] = a * c - b * s;
                        metade[i + f] = b * c + a * s;
                    }
                }
            }
        });
    }

    /// Atenção bidirecional entre todos os patches (`q`, `k`, `v`: `[n, cabecas·d]`).
    fn atencao(&self, calc: &dyn Calculo, q: &[f32], k: &[f32], v: &[f32], n: usize) -> Vec<f32> {
        #[cfg(feature = "cuda")]
        if let Some(g) = calc.gpu()
            && let Ok(o) = g.atencao_cheia(q, k, v, n, self.cabecas, self.d)
        {
            return o;
        }
        let _ = calc;
        let (h, d) = (self.cabecas, self.d);
        let mut saida = vec![0.0f32; n * h * d];
        saida.par_chunks_mut(d).enumerate().for_each(|(idx, out)| {
            let (t, cab) = (idx / h, idx % h);
            let qv = &q[(t * h + cab) * d..(t * h + cab + 1) * d];
            let mut pesos: Vec<f32> = (0..n).map(|j| ops::dot(qv, &k[(j * h + cab) * d..(j * h + cab + 1) * d])).collect();
            let max = pesos.iter().copied().fold(f32::NEG_INFINITY, f32::max);
            let mut soma = 0.0;
            for w in pesos.iter_mut() {
                *w = (*w - max).exp();
                soma += *w;
            }
            for (j, w) in pesos.iter().enumerate() {
                let a = w / soma;
                for (o, vv) in out.iter_mut().zip(&v[(j * h + cab) * d..(j * h + cab + 1) * d]) {
                    *o += a * vv;
                }
            }
        });
        saida
    }

    /// cos/sen do RoPE 2D: `[n][2][f]` (eixo x, depois y).
    fn tabelas_rope(&self, pt: &imagem::Patches) -> (Vec<f32>, Vec<f32>) {
        let (n, f) = (pt.posicoes.len(), self.inv_freq.len());
        let mut cs = vec![0.0f32; n * 2 * f];
        let mut sn = vec![0.0f32; n * 2 * f];
        for (t, &(cx, cy)) in pt.posicoes.iter().enumerate() {
            for (eixo, pos) in [cx, cy].into_iter().enumerate() {
                for (i, fr) in self.inv_freq.iter().enumerate() {
                    let (s, c) = (pos as f32 * fr).sin_cos();
                    cs[(t * 2 + eixo) * f + i] = c;
                    sn[(t * 2 + eixo) * f + i] = s;
                }
            }
        }
        (cs, sn)
    }

    /// Embedder na RAM: 2·(p − 0,5) → (linear depois) + posição x + posição y. Devolve (entrada da linear,
    /// soma das posições).
    fn posicoes_somadas(&self, pt: &imagem::Patches) -> Result<Vec<f32>> {
        let h = self.hidden;
        let mut pos = vec![0.0f32; pt.posicoes.len() * h];
        for (t, &(cx, cy)) in pt.posicoes.iter().enumerate() {
            let (cx, cy) = (cx as usize, cy as usize);
            if cx >= self.tamanho_posicao || cy >= self.tamanho_posicao {
                bail!("posição de patch fora da tabela ({cx}, {cy})");
            }
            let ex = &self.posicao[cx * h..(cx + 1) * h];
            let ey = &self.posicao[(self.tamanho_posicao + cy) * h..(self.tamanho_posicao + cy + 1) * h];
            for ((v, a), b) in pos[t * h..(t + 1) * h].iter_mut().zip(ex).zip(ey) {
                *v = a + b;
            }
        }
        Ok(pos)
    }

    /// Média dos blocos pooling × pooling pela posição, × √hidden, RMSNorm sem peso (antes da projeção).
    fn agrupar(&self, x: &[f32], pt: &imagem::Patches) -> Vec<f32> {
        let h = self.hidden;
        let (kk, lg) = (self.pooling, pt.largura / self.pooling);
        let soft = pt.posicoes.len() / (kk * kk);
        let mut pool = vec![0.0f32; soft * h];
        for (t, &(cx, cy)) in pt.posicoes.iter().enumerate() {
            let alvo = (cx as usize / kk) + lg * (cy as usize / kk);
            for (o, v) in pool[alvo * h..(alvo + 1) * h].iter_mut().zip(&x[t * h..(t + 1) * h]) {
                *o += v;
            }
        }
        let raiz = (h as f32).sqrt();
        pool.iter_mut().for_each(|v| *v = (*v / (kk * kk) as f32) * raiz);
        ops::rmsnorm(&pool, &vec![1.0; h], self.eps)
    }

    /// A torre inteira na placa: os buffers não saem de lá; sobem os patches, as posições e as tabelas do RoPE,
    /// descem os patches codificados (uma espera).
    #[cfg(feature = "cuda")]
    fn codificar_na_placa(&self, g: &crate::gpu::Gpu, pt: &imagem::Patches) -> anyhow::Result<Vec<f32>> {
        let (h, n, nh, d) = (self.hidden, pt.posicoes.len(), self.cabecas, self.d);
        let inter = self.camadas[0].gate.l.saida;
        g.ativar()?;
        let px: Vec<f32> = pt.valores.iter().map(|v| 2.0 * (v - 0.5)).collect();
        let pos = self.posicoes_somadas(pt)?;
        let (cs, sn) = self.tabelas_rope(pt);
        let bpx = g.buf(px.len())?;
        let (x, e, lim, q, k, v, a, o) = (g.buf(n * h)?, g.buf(n * h)?, g.buf(n * inter.max(h))?, g.buf(n * h)?, g.buf(n * h)?, g.buf(n * h)?, g.buf(n * h)?, g.buf(n * h)?);
        let (gg, uu, meio, bpos, bcs, bsn) = (g.buf(n * inter)?, g.buf(n * inter)?, g.buf(n * inter)?, g.buf(pos.len())?, g.buf(cs.len())?, g.buf(sn.len())?);
        g.subir(bpx.p, &px)?;
        g.subir(bpos.p, &pos)?;
        g.subir(bcs.p, &cs)?;
        g.subir(bsn.p, &sn)?;
        // embedder: linear + posições
        let w = g.peso_de(&self.entrada_proj)?;
        g.r_gemm(x.p, &w, bpx.p, self.entrada_proj.entrada, h, n)?;
        g.r_somar_escalar(x.p, x.p, bpos.p, n * h, 1.0)?;
        // linear recortada: limita a entrada numa cópia, gemm, limita a saída no lugar
        let lin = |l: &LinearRecortada, y: crate::gpu::Ptr, entrada: crate::gpu::Ptr| -> anyhow::Result<()> {
            let ne = n * l.l.entrada;
            g.r_limitar(lim.p, entrada, ne, l.entrada.0, l.entrada.1)?;
            g.r_gemm(y, &*g.peso_de(&l.l)?, lim.p, l.l.entrada, l.l.saida, n)?;
            g.r_limitar(y, y, n * l.l.saida, l.saida.0, l.saida.1)
        };
        let f = self.inv_freq.len();
        for cam in &self.camadas {
            let (wq, wk) = (g.vetor_residente(&cam.q_norma)?, g.vetor_residente(&cam.k_norma)?);
            let (n1, n2, n3, n4) =
                (g.vetor_residente(&cam.norma_entrada)?, g.vetor_residente(&cam.norma_pos_atencao)?, g.vetor_residente(&cam.norma_pre_ffn)?, g.vetor_residente(&cam.norma_pos_ffn)?);
            g.r_rmsnorm(e.p, x.p, n1.p, n, h, self.eps, 1.0)?;
            lin(&cam.q, a.p, e.p)?;
            g.r_norma_rope2d(q.p, a.p, wq.p, (bcs.p, bsn.p), n, nh, d, f, self.eps)?;
            lin(&cam.k, a.p, e.p)?;
            g.r_norma_rope2d(k.p, a.p, wk.p, (bcs.p, bsn.p), n, nh, d, f, self.eps)?;
            lin(&cam.v, a.p, e.p)?;
            g.r_norma_rope2d(v.p, a.p, 0, (bcs.p, bsn.p), n, nh, d, f, self.eps)?;
            g.r_atencao_cheia(a.p, q.p, k.p, v.p, n, nh, d)?;
            lin(&cam.o, o.p, a.p)?;
            g.r_somar_norma(x.p, o.p, n2.p, n, h, self.eps, 1.0)?;
            g.r_rmsnorm(e.p, x.p, n3.p, n, h, self.eps, 1.0)?;
            lin(&cam.gate, gg.p, e.p)?;
            lin(&cam.up, uu.p, e.p)?;
            g.r_gelu_mul(meio.p, (gg.p, inter), (uu.p, inter), n, inter)?;
            lin(&cam.down, o.p, meio.p)?;
            g.r_somar_norma(x.p, o.p, n4.p, n, h, self.eps, 1.0)?;
        }
        let mut xs = vec![0.0f32; n * h];
        g.baixar(&mut xs, x.p)?;
        Ok(xs)
    }

    /// Patches prontos → soft tokens já projetados para o texto (`[soft, hidden do texto]`).
    fn codificar_patches_(&self, calc: &dyn Calculo, pt: &imagem::Patches) -> Result<Vec<f32>> {
        let (h, n) = (self.hidden, pt.posicoes.len());
        #[cfg(feature = "cuda")]
        if let Some(g) = calc.gpu()
            && n > 0
            && pt.largura.is_multiple_of(self.pooling)
            && pt.altura.is_multiple_of(self.pooling)
        {
            let x = self.codificar_na_placa(g, pt)?;
            let normado = self.agrupar(&x, pt);
            return Ok(calc.linear(&normado, n / (self.pooling * self.pooling), &self.projecao));
        }
        if n == 0 || !pt.largura.is_multiple_of(self.pooling) || !pt.altura.is_multiple_of(self.pooling) {
            bail!("grade de patches {}×{} não divide pelo pooling {}", pt.largura, pt.altura, self.pooling);
        }
        // embedder: 2·(p − 0,5) → linear + posição (x) + posição (y)
        let px: Vec<f32> = pt.valores.iter().map(|v| 2.0 * (v - 0.5)).collect();
        let mut x = calc.linear(&px, n, &self.entrada_proj);
        for (t, &(cx, cy)) in pt.posicoes.iter().enumerate() {
            let (cx, cy) = (cx as usize, cy as usize);
            if cx >= self.tamanho_posicao || cy >= self.tamanho_posicao {
                bail!("posição de patch fora da tabela ({cx}, {cy})");
            }
            let ex = &self.posicao[cx * h..(cx + 1) * h];
            let ey = &self.posicao[(self.tamanho_posicao + cy) * h..(self.tamanho_posicao + cy + 1) * h];
            for ((v, a), b) in x[t * h..(t + 1) * h].iter_mut().zip(ex).zip(ey) {
                *v += a + b;
            }
        }
        // cos/sen do RoPE 2D: por patch, eixo (x, y) e frequência
        let f = self.inv_freq.len();
        let mut cs = vec![0.0f32; n * 2 * f];
        let mut sn = vec![0.0f32; n * 2 * f];
        for (t, &(cx, cy)) in pt.posicoes.iter().enumerate() {
            for (eixo, pos) in [cx, cy].into_iter().enumerate() {
                for (i, fr) in self.inv_freq.iter().enumerate() {
                    let (s, c) = (pos as f32 * fr).sin_cos();
                    cs[(t * 2 + eixo) * f + i] = c;
                    sn[(t * 2 + eixo) * f + i] = s;
                }
            }
        }
        for cam in &self.camadas {
            let e = ops::rmsnorm(&x, &cam.norma_entrada, self.eps);
            let mut q = cam.q.aplicar(calc, &e, n);
            let mut k = cam.k.aplicar(calc, &e, n);
            let mut v = cam.v.aplicar(calc, &e, n);
            self.norma_rope(&mut q, Some(&cam.q_norma), &cs, &sn);
            self.norma_rope(&mut k, Some(&cam.k_norma), &cs, &sn);
            self.norma_rope(&mut v, None, &cs, &sn);
            let a = self.atencao(calc, &q, &k, &v, n);
            let o = cam.o.aplicar(calc, &a, n);
            ops::somar_em(&mut x, &ops::rmsnorm(&o, &cam.norma_pos_atencao, self.eps));
            let e = ops::rmsnorm(&x, &cam.norma_pre_ffn, self.eps);
            let g = cam.gate.aplicar(calc, &e, n);
            let u = cam.up.aplicar(calc, &e, n);
            let meio: Vec<f32> = g.par_iter().zip(&u).map(|(a, b)| ops::gelu_tanh(*a) * b).collect();
            let m = cam.down.aplicar(calc, &meio, n);
            ops::somar_em(&mut x, &ops::rmsnorm(&m, &cam.norma_pos_ffn, self.eps));
        }
        // média de blocos pooling × pooling pela posição (ordem: linha a linha da grade reduzida) e × √hidden
        let (kk, lg) = (self.pooling, pt.largura / self.pooling);
        let soft = n / (kk * kk);
        let mut pool = vec![0.0f32; soft * h];
        for (t, &(cx, cy)) in pt.posicoes.iter().enumerate() {
            let alvo = (cx as usize / kk) + lg * (cy as usize / kk);
            for (o, v) in pool[alvo * h..(alvo + 1) * h].iter_mut().zip(&x[t * h..(t + 1) * h]) {
                *o += v;
            }
        }
        let raiz = (h as f32).sqrt();
        pool.iter_mut().for_each(|v| *v = (*v / (kk * kk) as f32) * raiz);
        // projeção para o texto: RMSNorm sem peso → linear
        let normado = ops::rmsnorm(&pool, &vec![1.0; h], self.eps);
        Ok(calc.linear(&normado, soft, &self.projecao))
    }
}

impl Visao for VisaoGemma4 {
    fn tokens(&self) -> TokensImagem {
        self.tokens
    }

    fn soft_tokens(&self, largura: usize, altura: usize, orcamento: usize) -> Result<usize> {
        let (th, tw) = imagem::tamanho_alvo(altura, largura, self.patch, orcamento * self.pooling * self.pooling, self.pooling)?;
        Ok((th / self.patch) * (tw / self.patch) / (self.pooling * self.pooling))
    }

    fn codificar(&self, calc: &dyn Calculo, rgb: &[u8], largura: usize, altura: usize, orcamento: usize) -> Result<Vec<f32>> {
        if ![70, 140, 280, 560, 1120].contains(&orcamento) {
            bail!("orçamento de tokens de imagem {orcamento}: use 70, 140, 280, 560 ou 1120");
        }
        let pt = imagem::preparar(rgb, largura, altura, self.patch, orcamento * self.pooling * self.pooling, self.pooling)?;
        self.codificar_patches_(calc, &pt)
    }

    fn codificar_patches(&self, calc: &dyn Calculo, pt: &imagem::Patches) -> Result<Vec<f32>> {
        self.codificar_patches_(calc, pt)
    }
}
