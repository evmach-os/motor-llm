//! LFM3 (Liquid AI) — <https://huggingface.co/LiquidAI/LFM3-1.7B>, `modeling_lfm3.py`.
//! Híbrido: convolução curta com porta + atenção global/janela. Cada bloco cita a classe oficial.
//! O LFM3-VL (`lfm3_vl`) tem este mesmo texto em `text_config` e `model.language_model.*`; a torre de visão
//! (`model.vision_tower.*`) e o projetor ainda não são lidos (só texto).

use crate::comum::*;
use crate::formatos::Cache;
use crate::ops;
use crate::pesos::Pesos;
use anyhow::{Result, bail};
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Deserialize)]
struct Rope {
    rope_theta: f64,
    #[serde(default = "um")]
    partial_rotary_factor: f64,
}
fn um() -> f64 {
    1.0
}

#[derive(Deserialize)]
struct Config {
    hidden_size: usize,
    num_hidden_layers: usize,
    num_attention_heads: usize,
    num_key_value_heads: usize,
    head_dim: usize,
    layer_types: Vec<String>,
    conv_bias: bool,
    norm_eps: f32,
    rope_parameters: HashMap<String, Rope>,
    sliding_window: usize,
    tie_word_embeddings: bool,
    use_sandwich_norm: bool,
}

/// `Lfm3ShortConv`
struct Conv {
    in_proj: Linear,
    out_proj: Linear,
    /// `[hidden, largura]`
    peso: Vec<f32>,
    largura: usize,
}

/// `Lfm3Attention`
struct Atencao {
    q: Linear,
    k: Linear,
    v: Linear,
    o: Linear,
    porta: Linear,
    q_norm: Vec<f32>,
    k_norm: Vec<f32>,
    inv_freq: Vec<f32>,
    janela: Option<usize>,
}

#[allow(clippy::large_enum_variant)] // um por camada, criado uma vez: o tamanho não pesa
enum Operador {
    Conv(Conv),
    Atencao(Atencao),
}

/// `Lfm3MLP`: w2(silu(w1·x) ⊙ w3·x)
struct Mlp {
    w1: Linear,
    w2: Linear,
    w3: Linear,
}

/// `Lfm3DecoderLayer`
struct Camada {
    operador: Operador,
    mlp: Mlp,
    norma_operador: Vec<f32>,
    norma_ffn: Vec<f32>,
    pos_norma_operador: Option<Vec<f32>>,
    pos_norma_ffn: Option<Vec<f32>>,
}

impl Camada {
    fn lineares(&self) -> Vec<&Linear> {
        let mut ls = vec![&self.mlp.w1, &self.mlp.w2, &self.mlp.w3];
        match &self.operador {
            Operador::Conv(c) => ls.extend([&c.in_proj, &c.out_proj]),
            Operador::Atencao(a) => ls.extend([&a.q, &a.k, &a.v, &a.o, &a.porta]),
        }
        ls
    }
}

pub struct Lfm3 {
    cfg: Config,
    /// também é a cabeça de saída (pesos amarrados)
    embedding: Embedding,
    /// cabeça de saída amarrada ao embedding (compartilha a matriz bf16, sem cópia)
    cabeca: Linear,
    camadas: Vec<Camada>,
    norma_final: Vec<f32>,
    /// o formato do cache KV das camadas de atenção (o histórico da convolução fica em f32)
    cache: FormatoCache,
}

impl Lfm3 {
    /// As variantes que o motor executa, conferidas só pelo `config.json` (antes de baixar os pesos).
    pub fn conferir(cfg_json: &serde_json::Value) -> Result<()> {
        Self::config(cfg_json).map(|_| ())
    }

    fn config(cfg_json: &serde_json::Value) -> Result<Config> {
        let texto = if cfg_json["model_type"] == "lfm3_vl" { &cfg_json["text_config"] } else { cfg_json };
        let cfg: Config = serde_json::from_value(texto.clone()).map_err(|e| anyhow::anyhow!("config.json do LFM3 fora do esperado: {e}"))?;
        if cfg.conv_bias || !cfg.tie_word_embeddings {
            bail!("LFM3 com conv_bias ou sem pesos amarrados: não implementado");
        }
        if cfg.layer_types.len() != cfg.num_hidden_layers {
            bail!("LFM3: {} tipos de camada para {} camadas", cfg.layer_types.len(), cfg.num_hidden_layers);
        }
        if let Some(outro) = cfg.layer_types.iter().find(|t| !matches!(t.as_str(), "conv" | "full_attention" | "sliding_attention")) {
            bail!("LFM3 com camada '{outro}': não implementado");
        }
        Ok(cfg)
    }

    pub fn kv_por_camada(cfg_json: &serde_json::Value) -> Result<Vec<(usize, usize)>> {
        let c = Self::config(cfg_json)?;
        Ok(c.layer_types.iter().filter(|t| *t != "conv").map(|_| (c.num_key_value_heads, c.head_dim)).collect())
    }

    pub fn carregar(cfg_json: &serde_json::Value, p: &Pesos) -> Result<Self> {
        let cfg = Self::config(cfg_json)?;
        // o texto: `model.*` (LFM3) ou `model.language_model.*` (LFM3-VL)
        let base = if p.existe("model.language_model.embed_tokens.weight") { "model.language_model" } else { "model" };
        let lin = |n: &str| Linear::f32(p, n);
        let mut camadas = Vec::new();
        for i in 0..cfg.num_hidden_layers {
            let pre = format!("{base}.layers.{i}");
            let operador = match cfg.layer_types[i].as_str() {
                "conv" => {
                    // `[hidden, 1, largura]` (transformers) ou `[hidden, largura, 1]` (MLX): mesma ordem na memória
                    let pc = p.tensor(&format!("{pre}.conv.conv.weight"))?;
                    Operador::Conv(Conv {
                        in_proj: lin(&format!("{pre}.conv.in_proj.weight"))?,
                        out_proj: lin(&format!("{pre}.conv.out_proj.weight"))?,
                        largura: pc.dados.len() / cfg.hidden_size,
                        peso: pc.dados,
                    })
                }
                tipo @ ("full_attention" | "sliding_attention") => {
                    let r = &cfg.rope_parameters[tipo];
                    Operador::Atencao(Atencao {
                        q: lin(&format!("{pre}.self_attn.q_proj.weight"))?,
                        k: lin(&format!("{pre}.self_attn.k_proj.weight"))?,
                        v: lin(&format!("{pre}.self_attn.v_proj.weight"))?,
                        o: lin(&format!("{pre}.self_attn.o_proj.weight"))?,
                        porta: lin(&format!("{pre}.self_attn.gate_proj.weight"))?,
                        q_norm: p.vetor(&format!("{pre}.self_attn.q_norm.weight"))?,
                        k_norm: p.vetor(&format!("{pre}.self_attn.k_norm.weight"))?,
                        inv_freq: inv_freq_cauda_zerada(r.rope_theta, cfg.head_dim, r.partial_rotary_factor),
                        janela: (tipo == "sliding_attention").then_some(cfg.sliding_window),
                    })
                }
                outro => bail!("LFM3: tipo de camada {outro}"),
            };
            let s = cfg.use_sandwich_norm;
            camadas.push(Camada {
                operador,
                mlp: Mlp {
                    w1: lin(&format!("{pre}.feed_forward.w1.weight"))?,
                    w2: lin(&format!("{pre}.feed_forward.w2.weight"))?,
                    w3: lin(&format!("{pre}.feed_forward.w3.weight"))?,
                },
                norma_operador: p.vetor(&format!("{pre}.operator_norm.weight"))?,
                norma_ffn: p.vetor(&format!("{pre}.ffn_norm.weight"))?,
                pos_norma_operador: if s { Some(p.vetor(&format!("{pre}.post_operator_norm.weight"))?) } else { None },
                pos_norma_ffn: if s { Some(p.vetor(&format!("{pre}.post_ffn_norm.weight"))?) } else { None },
            });
        }
        let embedding = Embedding::f32(p, &format!("{base}.embed_tokens.weight"))?;
        Ok(Self {
            cabeca: embedding.cabeca()?,
            embedding,
            norma_final: p.vetor(&format!("{base}.embedding_norm.weight"))?,
            camadas,
            cache: cache_da_carga(),
            cfg,
        })
    }

    /// `Lfm3ShortConv.forward`: B, C, x = in_proj(h); y = C ⊙ conv_causal(B ⊙ x); out_proj(y)
    fn conv(&self, calc: &dyn Calculo, cv: &Conv, entrada: &[f32], t: usize, historico: &mut Vec<f32>) -> Vec<f32> {
        let h = self.cfg.hidden_size;
        let k = cv.largura;
        let bcx = calc.linear(entrada, t, &cv.in_proj); // [t, 3h] = B | C | x
        // B ⊙ x, com as k-1 entradas anteriores na frente (o "padding causal")
        let mut seq = historico.clone();
        for ti in 0..t {
            let r = &bcx[ti * 3 * h..(ti + 1) * 3 * h];
            seq.extend((0..h).map(|c| r[c] * r[2 * h + c]));
        }
        let conv = ops::conv_causal(&seq, t, h, &cv.peso, k);
        let mut y = vec![0.0f32; t * h];
        for ti in 0..t {
            for c in 0..h {
                y[ti * h + c] = bcx[ti * 3 * h + h + c] * conv[ti * h + c]; // C ⊙ conv
            }
        }
        *historico = seq[seq.len() - (k - 1) * h..].to_vec();
        calc.linear(&y, t, &cv.out_proj)
    }

    /// `Lfm3Attention.forward`: QK-norm, RoPE (parcial nas globais), GQA, janela, porta sigmoide por cabeça.
    #[allow(clippy::too_many_arguments)]
    fn atencao(
        &self,
        calc: &dyn Calculo,
        at: &Atencao,
        entrada: &[f32],
        t: usize,
        pos0: usize,
        kc: &mut Cache,
        vc: &mut Cache,
    ) -> Vec<f32> {
        let (nq, nkv, d) = (self.cfg.num_attention_heads, self.cfg.num_key_value_heads, self.cfg.head_dim);
        let eps = self.cfg.norm_eps;
        // q, k, v e a porta leem a mesma entrada: uma chamada só (na GPU, uma multiplicação só)
        let mut r = calc.lineares(entrada, t, &[&at.q, &at.k, &at.v, &at.porta]).into_iter();
        let (q, k, v, porta) = (r.next().unwrap(), r.next().unwrap(), r.next().unwrap(), r.next().unwrap()); // porta: [t, nq]
        let mut q = ops::rmsnorm(&q, &at.q_norm, eps);
        let mut k = ops::rmsnorm(&k, &at.k_norm, eps);
        ops::rope_cabecas(&mut q, t, nq, d, pos0, &at.inv_freq);
        ops::rope_cabecas(&mut k, t, nkv, d, pos0, &at.inv_freq);
        kc.acrescentar(&k);
        vc.acrescentar(&v);
        let mut saida = atencao_cache(&q, t, pos0, (nq, nkv, d), kc, vc, at.janela, 1.0 / (d as f32).sqrt());
        for (i, cab) in saida.chunks_mut(d).enumerate() {
            let g = ops::sigmoid(porta[i]);
            cab.iter_mut().for_each(|o| *o *= g);
        }
        calc.linear(&saida, t, &at.o)
    }
}

impl ModeloLLM for Lfm3 {
    fn descricao(&self) -> String {
        format!("lfm3 · {} camadas · hidden {}", self.cfg.num_hidden_layers, self.cfg.hidden_size)
    }
    fn hidden(&self) -> usize {
        self.cfg.hidden_size
    }
    fn tipos_camadas(&self) -> Vec<String> {
        self.cfg.layer_types.clone()
    }

    fn formato_cache(&self) -> FormatoCache {
        self.cache
    }
    fn bytes_pesos(&self) -> usize {
        let camadas: usize = self.camadas.iter().map(|c| c.lineares().iter().map(|l| l.bytes()).sum::<usize>()).sum();
        camadas + self.embedding.bytes() + self.embedding.bytes_da_cabeca(&self.cabeca)
    }

    fn novo_estado_com(&self, cache: FormatoCache) -> Estado {
        let h = self.cfg.hidden_size;
        let camadas = self
            .camadas
            .iter()
            .map(|c| match &c.operador {
                Operador::Conv(cv) => EstadoCamada::Conv { historico: vec![0.0; (cv.largura - 1) * h] },
                Operador::Atencao(_) => EstadoCamada::Kv { k: Cache::novo(cache), v: Cache::novo(cache) },
            })
            .collect();
        Estado { posicao: 0, camadas, gpu: None }
    }

    fn forward(&self, calc: &dyn Calculo, tokens: &[u32], estado: &mut Estado, mut obs: Option<&mut dyn Observador>) -> Vec<f32> {
        let h = self.cfg.hidden_size;
        let t = tokens.len();
        let eps = self.cfg.norm_eps;
        let (mut x, d_emb) = cronometrar(|| tokens.iter().flat_map(|&id| self.embedding.linha(id as usize)).collect::<Vec<f32>>());
        if let Some(o) = obs.as_deref_mut() {
            o.camada(0, &ultima(&x, h), d_emb, &[]);
        }
        for (i, (camada, est)) in self.camadas.iter().zip(estado.camadas.iter_mut()).enumerate() {
            let (_, d_op) = cronometrar(|| {
                let entrada = ops::rmsnorm(&x, &camada.norma_operador, eps);
                let mut saida = match (&camada.operador, est) {
                    (Operador::Conv(cv), EstadoCamada::Conv { historico }) => self.conv(calc, cv, &entrada, t, historico),
                    (Operador::Atencao(at), EstadoCamada::Kv { k, v }) => self.atencao(calc, at, &entrada, t, estado.posicao, k, v),
                    _ => unreachable!("estado não casa com a camada"),
                };
                if let Some(pn) = &camada.pos_norma_operador {
                    saida = ops::rmsnorm(&saida, pn, eps);
                }
                ops::somar_em(&mut x, &saida);
            });
            let (_, d_mlp) = cronometrar(|| {
                let entrada = ops::rmsnorm(&x, &camada.norma_ffn, eps);
                let m = &camada.mlp;
                let mut r = calc.lineares(&entrada, t, &[&m.w1, &m.w3]).into_iter();
                let (a, b) = (r.next().unwrap(), r.next().unwrap());
                let meio: Vec<f32> = a.iter().zip(&b).map(|(x, y)| ops::silu(*x) * y).collect();
                let mut ffn = calc.linear(&meio, t, &m.w2);
                if let Some(pn) = &camada.pos_norma_ffn {
                    ffn = ops::rmsnorm(&ffn, pn, eps);
                }
                ops::somar_em(&mut x, &ffn);
            });
            if let Some(o) = obs.as_deref_mut() {
                o.camada(i + 1, &ultima(&x, h), d_op + d_mlp, &[("operador", d_op), ("mlp", d_mlp)]);
            }
        }
        estado.posicao += t;
        let fim = ops::rmsnorm(&ultima(&x, h), &self.norma_final, eps);
        calc.linear(&fim, 1, &self.cabeca)
    }
}
