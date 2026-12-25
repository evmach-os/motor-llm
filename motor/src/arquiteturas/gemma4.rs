//! Gemma 4 (só o decodificador de texto) — `referencias-modelos/gemma-4-E2B-it-qat-mobile-transformers/`
//! (`modeling_gemma4.py` + `gemma_quant.py`). Torres de visão e áudio ignoradas.
//!
//! O que ele tem de diferente:
//! - **embedding por camada** (PLE): cada camada recebe um vetor de 256 próprio do token + do contexto;
//! - **KV compartilhado**: as últimas `num_kv_shared_layers` camadas não calculam K/V — leem o da
//!   última camada não compartilhada do mesmo tipo;
//! - cabeça de 512 nas globais (256 nas de janela), RoPE "proporcional", atenção SEM 1/√d (q/k normados);
//! - quatro normas por camada, `layer_scalar`, softcap dos logits;
//! - no checkpoint "QAT mobile", pesos inteiros de 2/4/8 bits com SRQ (ver `comum::Linear`).

use crate::comum::*;
use crate::formatos::Cache;
use crate::ops;
use crate::pesos::Pesos;
use anyhow::{Result, bail};
use rayon::prelude::*;
use serde::Deserialize;
use std::collections::HashMap;

#[cfg(feature = "cutile")]
#[path = "gemma4_cutile.rs"]
mod residente_cutile;

#[cfg(feature = "cuda")]
#[path = "gemma4_cuda.rs"]
mod residente_cuda;

#[path = "gemma4_visao.rs"]
pub mod visao;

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
    global_head_dim: usize,
    layer_types: Vec<String>,
    sliding_window: usize,
    rms_norm_eps: f32,
    rope_parameters: HashMap<String, Rope>,
    final_logit_softcapping: Option<f32>,
    hidden_size_per_layer_input: usize,
    num_kv_shared_layers: usize,
    #[serde(default)]
    attention_k_eq_v: bool,
    #[serde(default)]
    enable_moe_block: bool,
    /// o token cujo PLE as posições de mídia usam
    #[serde(default)]
    pad_token_id: u32,
}

struct Atencao {
    q: Linear,
    o: Linear,
    q_norm: Vec<f32>,
    /// `None` nas camadas de KV compartilhado
    kv: Option<(Linear, Linear, Vec<f32>)>, // (k_proj, v_proj, k_norm); v_norm não tem peso
    /// de qual camada ler o KV (ela mesma, se não for compartilhada)
    fonte_kv: usize,
    d: usize,
    janela: Option<usize>,
    inv_freq: Vec<f32>,
}

struct Camada {
    at: Atencao,
    gate: Linear,
    up: Linear,
    down: Linear,
    norma_entrada: Vec<f32>,
    norma_pos_atencao: Vec<f32>,
    norma_pre_ffn: Vec<f32>,
    norma_pos_ffn: Vec<f32>,
    ple_porta: Linear,
    ple_projecao: Linear,
    norma_pos_ple: Vec<f32>,
    escalar: f32,
}

impl Camada {
    fn lineares(&self) -> Vec<&Linear> {
        let mut ls = vec![&self.at.q, &self.at.o, &self.gate, &self.up, &self.down, &self.ple_porta, &self.ple_projecao];
        if let Some((k, v, _)) = &self.at.kv {
            ls.extend([k, v]);
        }
        ls
    }
}

pub struct Gemma4 {
    cfg: Config,
    embedding: Embedding,
    embedding_por_camada: Embedding,
    ple_projecao_modelo: Linear,
    ple_norma: Vec<f32>,
    camadas: Vec<Camada>,
    norma_final: Vec<f32>,
    cabeca: Linear,
    visao: Option<visao::VisaoGemma4>,
    /// o formato do cache KV das conversas (na RAM e na placa)
    cache: FormatoCache,
}

impl Gemma4 {
    /// As variantes que o motor executa, conferidas só pelo `config.json` (antes de baixar os pesos).
    pub fn conferir(cfg_json: &serde_json::Value) -> Result<()> {
        Self::config(cfg_json).map(|_| ())
    }

    fn config(cfg_json: &serde_json::Value) -> Result<Config> {
        let cfg: Config =
            serde_json::from_value(cfg_json["text_config"].clone()).map_err(|e| anyhow::anyhow!("config.json do Gemma 4 fora do esperado: {e}"))?;
        if cfg.enable_moe_block {
            bail!("Gemma 4 com mistura de especialistas (MoE, como o 26B-A4B): não implementado");
        }
        if cfg.attention_k_eq_v {
            bail!("Gemma 4 com atenção k=v (como o 31B): não implementado");
        }
        if cfg.layer_types.len() != cfg.num_hidden_layers || cfg.num_kv_shared_layers > cfg.num_hidden_layers {
            bail!("Gemma 4: {} tipos de camada para {} camadas", cfg.layer_types.len(), cfg.num_hidden_layers);
        }
        if let Some(outro) = cfg.layer_types.iter().find(|t| !matches!(t.as_str(), "full_attention" | "sliding_attention")) {
            bail!("Gemma 4 com camada '{outro}': não implementado");
        }
        if let Some(sem) = cfg.layer_types.iter().find(|t| !cfg.rope_parameters.contains_key(t.as_str())) {
            bail!("Gemma 4: sem rope_parameters para '{sem}'");
        }
        Ok(cfg)
    }

    /// Só as camadas que calculam K/V: as compartilhadas leem o cache de outra.
    pub fn kv_por_camada(cfg_json: &serde_json::Value) -> Result<Vec<(usize, usize)>> {
        let c = Self::config(cfg_json)?;
        let proprias = c.num_hidden_layers - c.num_kv_shared_layers;
        Ok(c.layer_types[..proprias].iter().map(|t| (c.num_key_value_heads, if t == "full_attention" { c.global_head_dim } else { c.head_dim })).collect())
    }

    pub fn carregar(cfg_json: &serde_json::Value, p: &Pesos) -> Result<Self> {
        let cfg = Self::config(cfg_json)?;
        let h = cfg.hidden_size;
        let n = cfg.num_hidden_layers;
        let ple = cfg.hidden_size_per_layer_input;
        let base = "model.language_model";
        let lin = |nome: &str, entrada: usize| Linear::carregar(p, nome, entrada);

        // KV compartilhado: a partir de `primeira_compartilhada`, cada camada lê o KV da ÚLTIMA camada
        // não compartilhada do mesmo tipo (`store_full_length_kv` no oficial).
        let primeira_compartilhada = n - cfg.num_kv_shared_layers;
        let fonte = |i: usize| -> usize {
            if i < primeira_compartilhada {
                return i;
            }
            (0..primeira_compartilhada).rev().find(|&j| cfg.layer_types[j] == cfg.layer_types[i]).expect("sem camada fonte")
        };

        let mut camadas = Vec::new();
        for i in 0..n {
            let pre = format!("{base}.layers.{i}");
            let global = cfg.layer_types[i] == "full_attention";
            let d = if global { cfg.global_head_dim } else { cfg.head_dim };
            let r = &cfg.rope_parameters[&cfg.layer_types[i]];
            let a = format!("{pre}.self_attn");
            let kv = if i < primeira_compartilhada {
                Some((lin(&format!("{a}.k_proj"), h)?, lin(&format!("{a}.v_proj"), h)?, p.vetor(&format!("{a}.k_norm.weight"))?))
            } else {
                None
            };
            let inter = if p.existe(&format!("{pre}.mlp.down_proj.weight_scale")) {
                // empacotado: a largura real vem da saída do gate
                p.vetor(&format!("{pre}.mlp.gate_proj.weight_scale"))?.len()
            } else {
                p.forma(&format!("{pre}.mlp.gate_proj.weight"))?[0]
            };
            camadas.push(Camada {
                at: Atencao {
                    q: lin(&format!("{a}.q_proj"), h)?,
                    o: lin(&format!("{a}.o_proj"), cfg.num_attention_heads * d)?,
                    q_norm: p.vetor(&format!("{a}.q_norm.weight"))?,
                    kv,
                    fonte_kv: fonte(i),
                    d,
                    janela: (!global).then_some(cfg.sliding_window),
                    inv_freq: inv_freq_cauda_zerada(r.rope_theta, d, r.partial_rotary_factor),
                },
                gate: lin(&format!("{pre}.mlp.gate_proj"), h)?,
                up: lin(&format!("{pre}.mlp.up_proj"), h)?,
                down: lin(&format!("{pre}.mlp.down_proj"), inter)?,
                norma_entrada: p.vetor(&format!("{pre}.input_layernorm.weight"))?,
                norma_pos_atencao: p.vetor(&format!("{pre}.post_attention_layernorm.weight"))?,
                norma_pre_ffn: p.vetor(&format!("{pre}.pre_feedforward_layernorm.weight"))?,
                norma_pos_ffn: p.vetor(&format!("{pre}.post_feedforward_layernorm.weight"))?,
                ple_porta: lin(&format!("{pre}.per_layer_input_gate"), h)?,
                ple_projecao: lin(&format!("{pre}.per_layer_projection"), ple)?,
                norma_pos_ple: p.vetor(&format!("{pre}.post_per_layer_input_norm.weight"))?,
                escalar: p.escalar(&format!("{pre}.layer_scalar"))?,
            });
        }

        let embedding = Embedding::carregar(p, &format!("{base}.embed_tokens"), h)?;
        // QAT mobile: `lm_head` próprio (inteiros de 2 bits). Versão normal: amarrada ao embedding
        // (`tie_word_embeddings`), compartilhando a matriz bf16.
        let cabeca = if p.existe("lm_head.weight") { lin("lm_head", h)? } else { embedding.cabeca()? };
        Ok(Self {
            embedding,
            // a maior tabela do modelo (262 mil × 35 × 256 = 2,35 bilhões de valores): fica em bf16 — só
            // se consulta uma linha por token
            embedding_por_camada: Embedding::por_camada(p, &format!("{base}.embed_tokens_per_layer"), n * ple)?,
            ple_projecao_modelo: lin(&format!("{base}.per_layer_model_projection"), h)?,
            ple_norma: p.vetor(&format!("{base}.per_layer_projection_norm.weight"))?,
            norma_final: p.vetor(&format!("{base}.norm.weight"))?,
            cabeca,
            camadas,
            cache: cache_da_carga(),
            cfg,
            visao: visao::VisaoGemma4::carregar(cfg_json, p)?,
        })
    }

    /// `Gemma4TextAttention.forward` (sem as contas de K/V nas camadas compartilhadas).
    #[allow(clippy::too_many_arguments)]
    fn atencao(&self, calc: &dyn Calculo, at: &Atencao, x: &[f32], t: usize, pos0: usize, estado: &mut Estado, i: usize) -> Vec<f32> {
        let c = &self.cfg;
        let (nq, nkv, d) = (c.num_attention_heads, c.num_key_value_heads, at.d);
        let eps = c.rms_norm_eps;
        // q, k, v leem a mesma entrada (a GPU funde se não houver SRQ; no QAT cada uma vai sozinha)
        let projecoes = match &at.kv {
            Some((kp, vp, _)) => calc.lineares(x, t, &[&at.q, kp, vp]),
            None => vec![calc.linear(x, t, &at.q)],
        };
        let mut r = projecoes.into_iter();
        let mut q = ops::rmsnorm(&r.next().unwrap(), &at.q_norm, eps);
        ops::rope_cabecas(&mut q, t, nq, d, pos0, &at.inv_freq);

        if let Some((_, _, k_norm)) = &at.kv {
            let mut k = ops::rmsnorm(&r.next().unwrap(), k_norm, eps);
            ops::rope_cabecas(&mut k, t, nkv, d, pos0, &at.inv_freq);
            let v = ops::rmsnorm(&r.next().unwrap(), &vec![1.0; d], eps); // v_norm sem peso
            if let EstadoCamada::Kv { k: kc, v: vc } = &mut estado.camadas[i] {
                kc.acrescentar(&k);
                vc.acrescentar(&v);
            }
        }
        let EstadoCamada::Kv { k: kc, v: vc } = &estado.camadas[at.fonte_kv] else { unreachable!("fonte sem KV") };
        // escala 1.0: q e k já saem normados (`self.scaling = 1.0` no oficial)
        let saida = atencao_cache(&q, t, pos0, (nq, nkv, d), kc, vc, at.janela, 1.0);
        calc.linear(&saida, t, &at.o)
    }

    /// PLE: `get_per_layer_inputs` + `project_per_layer_inputs` → `[t, n_camadas, ple]`.
    fn entradas_por_camada(&self, calc: &dyn Calculo, tokens: &[u32], emb: &[f32]) -> Vec<f32> {
        let c = &self.cfg;
        let (t, n, ple) = (tokens.len(), c.num_hidden_layers, c.hidden_size_per_layer_input);
        let escala_ple = (ple as f32).sqrt();
        let mut proj = calc.linear(emb, t, &self.ple_projecao_modelo);
        let escala_proj = (c.hidden_size as f32).powf(-0.5);
        proj.iter_mut().for_each(|v| *v *= escala_proj);
        let proj = ops::rmsnorm(&proj, &self.ple_norma, c.rms_norm_eps); // norma por bloco de `ple`
        let mut out = vec![0.0f32; t * n * ple];
        for (ti, &id) in tokens.iter().enumerate() {
            let linha = self.embedding_por_camada.linha(id as usize);
            for j in 0..n * ple {
                let token = linha[j] * escala_ple;
                out[ti * n * ple + j] = (proj[ti * n * ple + j] + token) * std::f32::consts::FRAC_1_SQRT_2;
            }
        }
        out
    }
}

impl ModeloLLM for Gemma4 {
    fn descricao(&self) -> String {
        format!("gemma4 · {} camadas · hidden {}", self.cfg.num_hidden_layers, self.cfg.hidden_size)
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
        camadas + self.embedding.bytes() + self.embedding.bytes_da_cabeca(&self.cabeca) + self.embedding_por_camada.bytes() + self.ple_projecao_modelo.bytes()
    }

    fn novo_estado_com(&self, cache: FormatoCache) -> Estado {
        let camadas = self
            .camadas
            .iter()
            .map(|c| if c.at.kv.is_some() { EstadoCamada::Kv { k: Cache::novo(cache), v: Cache::novo(cache) } } else { EstadoCamada::Compartilhado })
            .collect();
        Estado { posicao: 0, camadas, gpu: None }
    }

    fn visao(&self) -> Option<&dyn Visao> {
        self.visao.as_ref().map(|v| v as &dyn Visao)
    }

    #[cfg(feature = "cuda")]
    fn proximo_guloso(&self, calc: &dyn Calculo, id: u32, estado: &mut Estado) -> Option<u32> {
        let g = calc.gpu()?;
        estado.gpu.as_ref()?;
        Some(self.proximo_guloso_cuda(g, calc, id, estado).unwrap_or_else(|e| panic!("decode guloso na GPU: {e:#}")))
    }

    fn forward_resumo(&self, calc: &dyn Calculo, tokens: &[u32], estado: &mut Estado) -> (Vec<f32>, Vec<f32>) {
        #[cfg(feature = "cuda")]
        if let Some(g) = calc.gpu()
            && (estado.gpu.is_some() || (estado.posicao == 0 && self.cabe_residente_cuda()))
        {
            let e: Vec<Entrada> = tokens.iter().map(|&t| Entrada::Token(t)).collect();
            let mut r = Vec::new();
            let l = self.forward_cuda_resumo(g, calc, &e, estado, None, Some(&mut r)).unwrap_or_else(|e| panic!("forward residente na GPU: {e:#}"));
            return (l, r);
        }
        resumo_por_observador(self, calc, tokens, estado)
    }

    fn forward(&self, calc: &dyn Calculo, tokens: &[u32], estado: &mut Estado, obs: Option<&mut dyn Observador>) -> Vec<f32> {
        // GPU pelo cutile (estudo, Linux): só tokens
        #[cfg(feature = "cutile")]
        if let Some(g) = calc.gpu() {
            if estado.gpu.is_some() || (estado.posicao == 0 && estado.formato_cache() == FormatoCache::F32 && self.cabe_residente()) {
                return self.forward_gpu(g, calc, tokens, estado, obs).expect("forward residente na GPU");
            }
        }
        let e: Vec<Entrada> = tokens.iter().map(|&t| Entrada::Token(t)).collect();
        self.forward_entradas(calc, &e, estado, obs)
    }

    /// Cada posição é um token ou um vetor pronto (o soft token de uma imagem): o vetor entra como embedding
    /// e o PLE dele usa o token de preenchimento (`pad_token_id`), como no `Gemma4Model.forward` oficial.
    fn forward_entradas(&self, calc: &dyn Calculo, entradas: &[Entrada], estado: &mut Estado, mut obs: Option<&mut dyn Observador>) -> Vec<f32> {
        // GPU nativa: o forward inteiro na placa (ativação residente), se o modelo cabe nos kernels. Um estado
        // que começou na placa continua nela (o KV cache mora lá).
        #[cfg(feature = "cuda")]
        if let Some(g) = calc.gpu()
            && (estado.gpu.is_some() || (estado.posicao == 0 && self.cabe_residente_cuda()))
        {
            return self.forward_cuda(g, calc, entradas, estado, obs).unwrap_or_else(|e| panic!("forward residente na GPU: {e:#}"));
        }
        assert!(estado.gpu.is_none(), "estado com o KV cache na placa usado fora da GPU");
        let c = &self.cfg;
        let (h, t, eps, ple, n) = (c.hidden_size, entradas.len(), c.rms_norm_eps, c.hidden_size_per_layer_input, c.num_hidden_layers);
        let pos0 = estado.posicao;

        let escala_emb = (h as f32).sqrt();
        let (mut x, d_emb) = cronometrar(|| {
            entradas
                .iter()
                .flat_map(|e| match e {
                    Entrada::Token(id) => self.embedding.linha(*id as usize).into_iter().map(|v| v * escala_emb).collect::<Vec<f32>>(),
                    Entrada::Vetor(v) => v.to_vec(),
                })
                .collect::<Vec<f32>>()
        });
        if let Some(o) = obs.as_deref_mut() {
            o.camada(0, &ultima(&x, h), d_emb, &[]);
        }
        let ids_ple: Vec<u32> = entradas
            .iter()
            .map(|e| match e {
                Entrada::Token(id) => *id,
                Entrada::Vetor(_) => c.pad_token_id,
            })
            .collect();
        let por_camada = self.entradas_por_camada(calc, &ids_ple, &x);

        for (i, cam) in self.camadas.iter().enumerate() {
            // atenção (pré e pós-norma) + residual
            let (_, d_op) = cronometrar(|| {
                let entrada = ops::rmsnorm(&x, &cam.norma_entrada, eps);
                let a = self.atencao(calc, &cam.at, &entrada, t, pos0, estado, i);
                ops::somar_em(&mut x, &ops::rmsnorm(&a, &cam.norma_pos_atencao, eps));
            });

            // MLP com GELU-tanh (pré e pós-norma) + residual
            let (_, d_mlp) = cronometrar(|| {
                let entrada = ops::rmsnorm(&x, &cam.norma_pre_ffn, eps);
                let mut r = calc.lineares(&entrada, t, &[&cam.gate, &cam.up]).into_iter();
                let (g, u) = (r.next().unwrap(), r.next().unwrap());
                // em paralelo: ~700 mil tanh por token só aqui (MLP de até 12.288) — mesma conta, elemento a elemento
                let meio: Vec<f32> = g.par_iter().zip(&u).map(|(a, b)| ops::gelu_tanh(*a) * b).collect();
                ops::somar_em(&mut x, &ops::rmsnorm(&calc.linear(&meio, t, &cam.down), &cam.norma_pos_ffn, eps));
            });

            // entrada por camada: porta(x) → GELU → ⊙ PLE da camada i → projeção → norma → residual
            let (_, d_ple) = cronometrar(|| {
                let mut pg = calc.linear(&x, t, &cam.ple_porta); // [t, ple]
                for ti in 0..t {
                    let pl = &por_camada[(ti * n + i) * ple..(ti * n + i + 1) * ple];
                    for (v, e) in pg[ti * ple..(ti + 1) * ple].iter_mut().zip(pl) {
                        *v = ops::gelu_tanh(*v) * e;
                    }
                }
                let proj = calc.linear(&pg, t, &cam.ple_projecao);
                ops::somar_em(&mut x, &ops::rmsnorm(&proj, &cam.norma_pos_ple, eps));
                x.iter_mut().for_each(|v| *v *= cam.escalar);
            });
            if let Some(o) = obs.as_deref_mut() {
                o.camada(i + 1, &ultima(&x, h), d_op + d_mlp + d_ple, &[("operador", d_op), ("mlp", d_mlp), ("ple", d_ple)]);
            }
        }
        estado.posicao += t;
        let fim = ops::rmsnorm(&ultima(&x, h), &self.norma_final, eps);
        let mut logits = calc.linear(&fim, 1, &self.cabeca);
        if let Some(cap) = c.final_logit_softcapping {
            logits.par_iter_mut().for_each(|l| *l = (*l / cap).tanh() * cap); // 262 mil tanh: em paralelo
        }
        logits
    }
}

