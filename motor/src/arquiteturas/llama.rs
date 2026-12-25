//! A família do Llama: transformers densos de atenção completa com GQA, RoPE e MLP SwiGLU. Um arquivo só
//! cobre seis `model_type`, que diferem em detalhes:
//!
//! | `model_type` | Modelos | O que muda em relação ao Llama |
//! |---|---|---|
//! | `llama` | Llama 3.1/3.2 (`modeling_llama.py`), Manacá 1B | — (RoPE `llama3` nos 3.1+; bias nas lineares se `attention_bias`/`mlp_bias`) |
//! | `granite` | IBM Granite 4.2 (`modeling_granite.py`) | multiplicadores: embedding, escala da atenção, residual e logits |
//! | `granitemoehybrid` | IBM Granite 4.0 1B/350M (`modeling_granitemoehybrid.py`) | os do Granite + MLP fundida (`shared_mlp.input_linear` = porta ‖ cima); só a variante **toda de atenção** (sem Mamba, sem especialistas) |
//! | `mistral3` → `ministral3` | Ministral 3 (`modeling_ministral3.py`) | RoPE YaRN (com o fator de atenção), escala do Llama 4 na consulta, janela opcional; a torre de visão é ignorada |
//! | `qwen3` | Qwen3 denso, Tucano 3 (`modeling_qwen3.py`) | RMSNorm por cabeça no Q e no K (`q_norm`, `k_norm`) antes do RoPE; janela por camada (`use_sliding_window` + `max_window_layers` ou `layer_types`) |
//! | `qwen3_moe` | Qwen3 30B-A3B e outros com especialistas (`modeling_qwen3_moe.py`) | a atenção do `qwen3`; nas camadas esparsas, a MLP vira N especialistas e um roteador que escolhe alguns por token |
//!
//! Os especialistas ficam SEMPRE na RAM e são calculados pela CPU, mesmo com o modelo na placa: são quase todos os pesos
//! (29 de 30 bilhões no 30B-A3B), mas cada token só lê alguns.
//!
//! Tudo em f32 sobre os pesos bf16 (ou Q8, ou Q6), como os outros; na GPU, linear a linear.

use crate::comum::*;
use crate::formatos::Cache;
use crate::ops;
use crate::pesos::Pesos;
use anyhow::{Context, Result, anyhow, bail};
use rayon::prelude::*;
use serde_json::Value;

/// Como o RoPE escala as frequências.
#[derive(Debug, Clone, PartialEq)]
enum EscalaRope {
    Nenhuma,
    /// `_compute_linear_scaling_rope_parameters`: as frequências divididas pelo fator (Tucano 3)
    Linear { fator: f64 },
    /// `_compute_llama3_parameters`
    Llama3 { fator: f64, baixa: f64, alta: f64, contexto_original: f64 },
    /// `_compute_yarn_parameters`
    Yarn { fator: f64, contexto_original: f64, beta_rapido: f64, beta_lento: f64, fator_atencao: f64, truncar: bool },
}

#[derive(Debug, Clone)]
struct Cfg {
    tipo: String,
    h: usize,
    camadas: usize,
    nq: usize,
    nkv: usize,
    d: usize,
    eps: f32,
    /// Granite: `embedding_multiplier` (1 nos outros)
    mult_embedding: f32,
    /// Granite: `attention_multiplier`; nos outros, d^-½
    escala_atencao: f32,
    /// Granite: `residual_multiplier`
    mult_residual: f32,
    /// Granite: os logits saem divididos por `logits_scaling`
    escala_logits: f32,
    /// `false` = NoPE (Granite com `position_embedding_type` ≠ rope)
    rope: bool,
    theta: f64,
    escala_rope: EscalaRope,
    /// a janela de cada camada (`None` = atenção completa)
    janelas: Vec<Option<usize>>,
    /// Ministral 3: consulta × (1 + β·ln(1 + ⌊pos / contexto_original⌋))
    llama4: Option<(f32, usize)>,
    /// Granite híbrido: `shared_mlp.input_linear` traz porta e cima juntas
    mlp_fundida: bool,
    /// Qwen3: RMSNorm por cabeça no Q e no K (`q_norm`, `k_norm`), antes do RoPE
    normas_qk: bool,
    /// bias em q, k, v e o (`attention_bias`)
    bias_atencao: bool,
    /// bias na porta, no cima e no baixo (`mlp_bias`)
    bias_mlp: bool,
    /// Qwen3 MoE: a mistura de especialistas e as camadas que a usam
    especialistas: Option<CfgEspecialistas>,
}

/// Quantos pesos do modelo são de especialistas (que nunca vão para a placa), só pelo `config.json`; 0 = não tem.
pub fn pesos_dos_especialistas(cfg: &Value) -> u64 {
    let Ok(Cfg { especialistas: Some(e), h, .. }) = Cfg::ler(cfg) else { return 0 };
    let meio = cfg["moe_intermediate_size"].as_u64().unwrap_or(768);
    let camadas = e.esparsas.iter().filter(|x| **x).count() as u64;
    camadas * e.quantos as u64 * 3 * h as u64 * meio
}

#[derive(Debug, Clone, PartialEq)]
struct CfgEspecialistas {
    quantos: usize,
    por_token: usize,
    /// `norm_topk_prob`: os pesos dos escolhidos somam 1
    normalizar: bool,
    /// a camada é esparsa? (`Qwen3MoeDecoderLayer.__init__`)
    esparsas: Vec<bool>,
}

impl CfgEspecialistas {
    fn ler(c: &Value, camadas: usize) -> Result<Self> {
        // o `attribute_map` oficial aceita os dois nomes
        let quantos = c["num_experts"].as_u64().or_else(|| c["num_local_experts"].as_u64()).unwrap_or(128) as usize;
        let por_token = c["num_experts_per_tok"].as_u64().unwrap_or(8) as usize;
        let passo = c["decoder_sparse_step"].as_u64().unwrap_or(1) as usize;
        if passo == 0 || (quantos > 0 && !(1..=quantos).contains(&por_token)) {
            bail!("qwen3_moe: {por_token} de {quantos} especialistas por token, a cada {passo} camadas: config inválido");
        }
        let densas: Vec<usize> = c["mlp_only_layers"].as_array().map(|a| a.iter().filter_map(|v| v.as_u64()).map(|v| v as usize).collect()).unwrap_or_default();
        let esparsas = (0..camadas).map(|i| quantos > 0 && !densas.contains(&i) && (i + 1).is_multiple_of(passo)).collect();
        Ok(Self { quantos, por_token, normalizar: c["norm_topk_prob"] == true, esparsas })
    }
}

fn numero(c: &Value, chave: &str) -> Result<usize> {
    c[chave].as_u64().map(|v| v as usize).ok_or_else(|| anyhow!("config.json sem {chave}"))
}

fn real(c: &Value, chave: &str) -> Option<f64> {
    c.get(chave).and_then(|v| v.as_f64())
}

/// A janela de cada camada do Qwen3, como a `Qwen3Config`: a janela só vale com `use_sliding_window`; as
/// camadas são as de `layer_types` ou, sem a lista, as de índice ≥ `max_window_layers`.
fn janelas_qwen3(c: &Value, camadas: usize) -> Result<Vec<Option<usize>>> {
    let janela = if c["use_sliding_window"] == true { c["sliding_window"].as_u64().map(|w| w as usize) } else { None };
    let tipos: Vec<String> = match c.get("layer_types").and_then(|v| v.as_array()) {
        Some(lista) => lista.iter().map(|t| t.as_str().unwrap_or_default().to_string()).collect(),
        None => {
            let a_partir = c["max_window_layers"].as_u64().map(|v| v as usize).unwrap_or(28);
            (0..camadas).map(|i| if janela.is_some() && i >= a_partir { "sliding_attention" } else { "full_attention" }.to_string()).collect()
        }
    };
    if tipos.len() != camadas {
        bail!("qwen3: {} tipos de camada para {camadas} camadas", tipos.len());
    }
    tipos
        .iter()
        .map(|t| match t.as_str() {
            "full_attention" => Ok(None),
            "sliding_attention" => Ok(janela),
            outro => bail!("qwen3 com camada '{outro}': não implementado"),
        })
        .collect()
}

impl Cfg {
    fn ler(cfg: &Value) -> Result<Self> {
        let topo = cfg["model_type"].as_str().unwrap_or_default();
        // Mistral 3 é multimodal: o texto mora em `text_config` (ministral3)
        let c = if topo == "mistral3" { &cfg["text_config"] } else { cfg };
        let tipo = c["model_type"].as_str().unwrap_or(topo).to_string();
        if !matches!(tipo.as_str(), "llama" | "granite" | "granitemoehybrid" | "ministral3" | "qwen3" | "qwen3_moe") {
            bail!("família do Llama: '{tipo}' não é uma das variantes implementadas");
        }
        let (h, camadas, nq) = (numero(c, "hidden_size")?, numero(c, "num_hidden_layers")?, numero(c, "num_attention_heads")?);
        let nkv = c["num_key_value_heads"].as_u64().map(|v| v as usize).unwrap_or(nq);
        let d = c["head_dim"].as_u64().filter(|v| *v > 0).map(|v| v as usize).unwrap_or(h / nq.max(1));
        if nq == 0 || nkv == 0 || !nq.is_multiple_of(nkv) {
            bail!("{nq} cabeças de consulta para {nkv} de chave/valor: não é múltiplo");
        }
        // bias nas lineares, como as classes oficiais: a atenção do Llama, do Granite e do Qwen3 segue
        // `attention_bias`; a MLP do Llama e do Granite segue `mlp_bias` (a do Qwen3 e a do Ministral 3 nunca têm;
        // a MLP fundida do Granite híbrido também não)
        let bias_atencao = c["attention_bias"] == true && tipo != "ministral3";
        let bias_mlp = c["mlp_bias"] == true && matches!(tipo.as_str(), "llama" | "granite");
        if tipo == "granitemoehybrid" && c["mlp_bias"] == true {
            bail!("Granite híbrido com bias na MLP: não implementado");
        }
        if let Some(a) = c["hidden_act"].as_str()
            && a != "silu"
        {
            bail!("{tipo} com ativação {a}: não implementado (só silu)");
        }
        let mut mlp_fundida = false;
        let mut rope = true;
        if tipo == "granitemoehybrid" {
            if c["num_local_experts"].as_u64().unwrap_or(0) > 0 {
                bail!("Granite híbrido com mistura de especialistas (MoE): não implementado");
            }
            // `layer_types` (o `layers_block_type` da classe oficial é só um apelido): attention | mamba
            let lista = c.get("layer_types").or_else(|| c.get("layers_block_type")).and_then(|v| v.as_array());
            let tipos: Vec<&str> = lista.map(|a| a.iter().filter_map(|x| x.as_str()).collect()).unwrap_or_default();
            if tipos.len() != camadas || tipos.iter().any(|t| *t != "attention") {
                bail!("Granite híbrido com camadas Mamba: não implementado (só a variante toda de atenção, como o granite-4.0-1b)");
            }
            mlp_fundida = true;
            rope = c["position_embedding_type"].as_str() == Some("rope");
        }
        let granite = tipo.starts_with("granite");
        // RoPE: formato novo (`rope_parameters`) ou antigo (`rope_theta` + `rope_scaling`)
        let rp = c.get("rope_parameters").filter(|v| v.is_object()).or_else(|| c.get("rope_scaling").filter(|v| v.is_object()));
        let theta = rp.and_then(|r| real(r, "rope_theta")).or_else(|| real(c, "rope_theta")).unwrap_or(10_000.0);
        let tipo_rope = rp.and_then(|r| r["rope_type"].as_str().or_else(|| r["type"].as_str())).unwrap_or("default");
        let escala_rope = match (tipo_rope, rp) {
            ("default", _) | (_, None) => EscalaRope::Nenhuma,
            ("linear", Some(r)) => EscalaRope::Linear { fator: real(r, "factor").context("rope linear sem factor")? },
            ("llama3", Some(r)) => EscalaRope::Llama3 {
                fator: real(r, "factor").context("rope llama3 sem factor")?,
                baixa: real(r, "low_freq_factor").context("rope llama3 sem low_freq_factor")?,
                alta: real(r, "high_freq_factor").context("rope llama3 sem high_freq_factor")?,
                contexto_original: real(r, "original_max_position_embeddings").context("rope llama3 sem original_max_position_embeddings")?,
            },
            ("yarn", Some(r)) => {
                let contexto_original = real(r, "original_max_position_embeddings").context("rope yarn sem original_max_position_embeddings")?;
                let fator = real(r, "factor").unwrap_or_else(|| real(c, "max_position_embeddings").unwrap_or(contexto_original) / contexto_original);
                let mscale = |escala: f64, m: f64| if escala <= 1.0 { 1.0 } else { 0.1 * m * escala.ln() + 1.0 };
                let fator_atencao = match (real(r, "attention_factor"), real(r, "mscale").filter(|m| *m != 0.0), real(r, "mscale_all_dim").filter(|m| *m != 0.0)) {
                    (Some(a), _, _) => a,
                    (None, Some(m), Some(md)) => mscale(fator, m) / mscale(fator, md),
                    _ => mscale(fator, 1.0),
                };
                EscalaRope::Yarn {
                    fator,
                    contexto_original,
                    beta_rapido: real(r, "beta_fast").filter(|b| *b != 0.0).unwrap_or(32.0),
                    beta_lento: real(r, "beta_slow").filter(|b| *b != 0.0).unwrap_or(1.0),
                    fator_atencao,
                    truncar: r["truncate"].as_bool().unwrap_or(true),
                }
            }
            (outro, _) => bail!("RoPE do tipo '{outro}': não implementado"),
        };
        if real(rp.unwrap_or(&Value::Null), "partial_rotary_factor").is_some_and(|f| f != 1.0) {
            bail!("RoPE parcial: não implementado nesta família");
        }
        let llama4 = rp.and_then(|r| {
            Some((real(r, "llama_4_scaling_beta")? as f32, real(r, "original_max_position_embeddings")? as usize)).filter(|(b, _)| *b != 0.0)
        });
        let janelas = match tipo.as_str() {
            "ministral3" => vec![c["sliding_window"].as_u64().map(|w| w as usize); camadas],
            "qwen3" => janelas_qwen3(c, camadas)?,
            // sem a escolha por camada: com `use_sliding_window`, a janela vale em todas
            "qwen3_moe" => vec![if c["use_sliding_window"] == true { c["sliding_window"].as_u64().map(|w| w as usize) } else { None }; camadas],
            _ => vec![None; camadas],
        };
        Ok(Self {
            eps: real(c, "rms_norm_eps").unwrap_or(1e-5) as f32,
            mult_embedding: if granite { real(c, "embedding_multiplier").unwrap_or(1.0) as f32 } else { 1.0 },
            // Granite: `attention_multiplier` substitui d^-½ (o padrão da GraniteConfig é 1,0)
            escala_atencao: if granite { real(c, "attention_multiplier").unwrap_or(1.0) as f32 } else { 1.0 / (d as f32).sqrt() },
            mult_residual: if granite { real(c, "residual_multiplier").unwrap_or(1.0) as f32 } else { 1.0 },
            escala_logits: if granite { real(c, "logits_scaling").unwrap_or(1.0) as f32 } else { 1.0 },
            h,
            camadas,
            nq,
            nkv,
            d,
            rope,
            theta,
            escala_rope,
            janelas,
            llama4,
            mlp_fundida,
            normas_qk: tipo.starts_with("qwen3"),
            especialistas: if tipo == "qwen3_moe" { Some(CfgEspecialistas::ler(c, camadas)?) } else { None },
            bias_atencao,
            bias_mlp,
            tipo,
        })
    }

    /// As frequências do RoPE (metade da cabeça) e o fator que multiplica cos e sin (YaRN).
    fn frequencias(&self) -> (Vec<f32>, f32) {
        let dim = self.d;
        let base: Vec<f64> = (0..dim / 2).map(|i| 1.0 / self.theta.powf((2 * i) as f64 / dim as f64)).collect();
        match &self.escala_rope {
            EscalaRope::Nenhuma => (base.iter().map(|&f| f as f32).collect(), 1.0),
            EscalaRope::Linear { fator } => (base.iter().map(|&f| (f / fator) as f32).collect(), 1.0),
            EscalaRope::Llama3 { fator, baixa, alta, contexto_original } => {
                let (onda_baixa, onda_alta) = (contexto_original / baixa, contexto_original / alta);
                let inv = base
                    .iter()
                    .map(|&f| {
                        let onda = 2.0 * std::f64::consts::PI / f;
                        let dividida = if onda > onda_baixa { f / fator } else { f };
                        if onda < onda_alta || onda > onda_baixa {
                            dividida
                        } else {
                            let suave = (contexto_original / onda - baixa) / (alta - baixa);
                            (1.0 - suave) * dividida / fator + suave * dividida
                        }
                    })
                    .map(|f| f as f32)
                    .collect();
                (inv, 1.0)
            }
            EscalaRope::Yarn { fator, contexto_original, beta_rapido, beta_lento, fator_atencao, truncar } => {
                let dim_f = dim as f64;
                let correcao = |rotacoes: f64| (dim_f * (contexto_original / (rotacoes * 2.0 * std::f64::consts::PI)).ln()) / (2.0 * self.theta.ln());
                let (mut baixo, mut alto) = (correcao(*beta_rapido), correcao(*beta_lento));
                if *truncar {
                    baixo = baixo.floor();
                    alto = alto.ceil();
                }
                let (baixo, mut alto) = (baixo.max(0.0), alto.min(dim_f - 1.0));
                if baixo == alto {
                    alto += 0.001;
                }
                let inv = base
                    .iter()
                    .enumerate()
                    .map(|(i, &extrapolada)| {
                        let rampa = ((i as f64 - baixo) / (alto - baixo)).clamp(0.0, 1.0);
                        let peso_extrapolada = 1.0 - rampa;
                        (extrapolada / fator) * (1.0 - peso_extrapolada) + extrapolada * peso_extrapolada
                    })
                    .map(|f| f as f32)
                    .collect();
                (inv, *fator_atencao as f32)
            }
        }
    }
}

struct Camada {
    q: Linear,
    k: Linear,
    v: Linear,
    o: Linear,
    mlp: Mlp,
    norma_entrada: Vec<f32>,
    norma_pos_atencao: Vec<f32>,
    /// Qwen3: RMSNorm de cada cabeça de consulta e de chave (peso direto, dimensão `head_dim`)
    norma_q: Option<Vec<f32>>,
    norma_k: Option<Vec<f32>>,
    bias: Bias,
}

impl Camada {
    fn lineares(&self) -> Vec<&Linear> {
        let mut ls = vec![&self.q, &self.k, &self.v, &self.o];
        match &self.mlp {
            Mlp::Densa { porta, cima, baixo } => ls.extend(porta.iter().chain([cima, baixo])),
            Mlp::Especialistas { roteador, lista } => {
                ls.push(roteador);
                ls.extend(lista.iter().flat_map(|e| [&e.porta, &e.cima, &e.baixo]));
            }
        }
        ls
    }
}

enum Mlp {
    /// porta e cima separadas (`gate_proj`, `up_proj`) ou fundidas (`shared_mlp.input_linear`)
    Densa { porta: Option<Linear>, cima: Linear, baixo: Linear },
    Especialistas { roteador: Linear, lista: Vec<Especialista> },
}

/// `Qwen3MoeMLP` de um especialista.
struct Especialista {
    porta: Linear,
    cima: Linear,
    baixo: Linear,
}

/// `Qwen3MoeTopKRouter` de um token: softmax sobre todos, os `k` maiores e, se pedido, os pesos deles somando 1.
fn escolher_especialistas(logits: &[f32], k: usize, normalizar: bool) -> Vec<(usize, f32)> {
    let maior = logits.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let probs: Vec<f32> = logits.iter().map(|l| (l - maior).exp()).collect();
    let soma: f32 = probs.iter().sum();
    let mut ordem: Vec<usize> = (0..logits.len()).collect();
    ordem.sort_by(|a, b| probs[*b].total_cmp(&probs[*a]));
    ordem.truncate(k);
    let total = if normalizar { ordem.iter().map(|&i| probs[i]).sum() } else { soma };
    ordem.into_iter().map(|i| (i, probs[i] / total)).collect()
}

/// `Qwen3MoeExperts.forward`: cada especialista roda uma vez, com todos os tokens que o escolheram.
fn especialistas(roteador: &Linear, lista: &[Especialista], c: &CfgEspecialistas, x: &[f32], t: usize) -> Vec<f32> {
    let h = roteador.entrada;
    let logits = Cpu.linear(x, t, roteador);
    let mut tokens: Vec<Vec<(usize, f32)>> = vec![Vec::new(); lista.len()];
    for (ti, linha) in logits.chunks(roteador.saida).enumerate() {
        for (e, peso) in escolher_especialistas(linha, c.por_token, c.normalizar) {
            tokens[e].push((ti, peso));
        }
    }
    let partes: Vec<Vec<f32>> = lista
        .par_iter()
        .zip(&tokens)
        .map(|(e, meus)| {
            if meus.is_empty() {
                return Vec::new();
            }
            let n = meus.len();
            let entrada: Vec<f32> = meus.iter().flat_map(|&(ti, _)| &x[ti * h..(ti + 1) * h]).copied().collect();
            let (mut g, u) = (Cpu.linear(&entrada, n, &e.porta), Cpu.linear(&entrada, n, &e.cima));
            g.iter_mut().zip(&u).for_each(|(a, b)| *a = ops::silu(*a) * b);
            Cpu.linear(&g, n, &e.baixo)
        })
        .collect();
    // a soma segue a ordem dos especialistas, como no oficial: o resultado não depende de qual terminou antes
    let mut y = vec![0.0f32; t * h];
    for (parte, meus) in partes.iter().zip(&tokens) {
        for (saida, &(ti, peso)) in parte.chunks(h).zip(meus) {
            y[ti * h..(ti + 1) * h].iter_mut().zip(saida).for_each(|(a, b)| *a += b * peso);
        }
    }
    y
}

/// O bias de cada linear da camada (`None` = a linear não tem).
#[derive(Default)]
struct Bias {
    q: Option<Vec<f32>>,
    k: Option<Vec<f32>>,
    v: Option<Vec<f32>>,
    o: Option<Vec<f32>>,
    porta: Option<Vec<f32>>,
    cima: Option<Vec<f32>>,
    baixo: Option<Vec<f32>>,
}

/// Soma o bias em cada linha de `y` (`[t, saida]`).
fn somar_bias(y: &mut [f32], bias: Option<&Vec<f32>>) {
    if let Some(b) = bias {
        for linha in y.chunks_mut(b.len()) {
            ops::somar_em(linha, b);
        }
    }
}

pub struct Llama {
    cfg: Cfg,
    embedding: Embedding,
    cabeca: Linear,
    camadas: Vec<Camada>,
    norma_final: Vec<f32>,
    inv_freq: Vec<f32>,
    /// YaRN: multiplica cos e sin (= consulta e chave giradas)
    fator_rope: f32,
    /// o formato do cache KV das conversas
    cache: FormatoCache,
}

impl Llama {
    /// As variantes que o motor executa, conferidas só pelo `config.json` (antes de baixar os pesos).
    pub fn conferir(cfg_json: &Value) -> Result<()> {
        Cfg::ler(cfg_json).map(|_| ())
    }

    pub fn kv_por_camada(cfg_json: &Value) -> Result<Vec<(usize, usize)>> {
        Cfg::ler(cfg_json).map(|c| vec![(c.nkv, c.d); c.camadas])
    }

    pub fn carregar(cfg_json: &Value, p: &Pesos) -> Result<Self> {
        let cfg = Cfg::ler(cfg_json)?;
        // os pesos de texto: `model.*` (Llama, Granite) ou `model.language_model.*` (Mistral 3, multimodal)
        let base = ["model.language_model", "language_model.model", "model"]
            .into_iter()
            .find(|b| p.existe(&format!("{b}.embed_tokens.weight")))
            .ok_or_else(|| anyhow!("{}: não achei embed_tokens nos pesos", cfg.tipo))?;
        let (h, nq, d) = (cfg.h, cfg.nq, cfg.d);
        let lin = |n: &str, entrada: usize| Linear::carregar(p, n, entrada);
        let ler_bias = |n: &str, tem: bool| -> Result<Option<Vec<f32>>> { if tem { p.vetor(&format!("{n}.bias")).map(Some) } else { Ok(None) } };
        let norma = |n: &str| -> Result<Option<Vec<f32>>> {
            if !cfg.normas_qk {
                return Ok(None);
            }
            let w = p.vetor(&format!("{n}.weight"))?;
            if w.len() != d {
                bail!("{n}: {} valores para cabeças de {d}", w.len());
            }
            Ok(Some(w))
        };
        let mut camadas = Vec::with_capacity(cfg.camadas);
        for i in 0..cfg.camadas {
            let pre = format!("{base}.layers.{i}");
            let a = format!("{pre}.self_attn");
            let m = format!("{pre}.mlp");
            let (ba, bm) = (cfg.bias_atencao, cfg.bias_mlp);
            let bias = Bias {
                q: ler_bias(&format!("{a}.q_proj"), ba)?,
                k: ler_bias(&format!("{a}.k_proj"), ba)?,
                v: ler_bias(&format!("{a}.v_proj"), ba)?,
                o: ler_bias(&format!("{a}.o_proj"), ba)?,
                porta: ler_bias(&format!("{m}.gate_proj"), bm)?,
                cima: ler_bias(&format!("{m}.up_proj"), bm)?,
                baixo: ler_bias(&format!("{m}.down_proj"), bm)?,
            };
            let esparsa = cfg.especialistas.as_ref().filter(|e| e.esparsas[i]);
            let mlp = if let Some(e) = esparsa {
                // o roteador fica como veio: é pequeno, e um arredondamento nele troca o especialista escolhido
                let roteador = com_precisao(Precisao::Original, || lin(&format!("{m}.gate"), h))?;
                if roteador.saida != e.quantos {
                    bail!("{m}.gate: {} saídas para {} especialistas", roteador.saida, e.quantos);
                }
                let lista = (0..e.quantos)
                    .map(|n| {
                        let porta = lin(&format!("{m}.experts.{n}.gate_proj"), h)?;
                        let meio = porta.saida;
                        Ok(Especialista { porta, cima: lin(&format!("{m}.experts.{n}.up_proj"), h)?, baixo: lin(&format!("{m}.experts.{n}.down_proj"), meio)? })
                    })
                    .collect::<Result<Vec<_>>>()?;
                Mlp::Especialistas { roteador, lista }
            } else if cfg.mlp_fundida {
                let m = format!("{pre}.shared_mlp");
                let fundida = lin(&format!("{m}.input_linear"), h)?;
                let meio = fundida.saida / 2;
                Mlp::Densa { porta: None, cima: fundida, baixo: lin(&format!("{m}.output_linear"), meio)? }
            } else {
                let porta = lin(&format!("{m}.gate_proj"), h)?;
                let meio = porta.saida;
                Mlp::Densa { porta: Some(porta), cima: lin(&format!("{m}.up_proj"), h)?, baixo: lin(&format!("{m}.down_proj"), meio)? }
            };
            camadas.push(Camada {
                q: lin(&format!("{a}.q_proj"), h)?,
                k: lin(&format!("{a}.k_proj"), h)?,
                v: lin(&format!("{a}.v_proj"), h)?,
                o: lin(&format!("{a}.o_proj"), nq * d)?,
                mlp,
                norma_entrada: p.vetor(&format!("{pre}.input_layernorm.weight"))?,
                norma_pos_atencao: p.vetor(&format!("{pre}.post_attention_layernorm.weight"))?,
                norma_q: norma(&format!("{a}.q_norm"))?,
                norma_k: norma(&format!("{a}.k_norm"))?,
                bias,
            });
        }
        let embedding = Embedding::carregar(p, &format!("{base}.embed_tokens"), h)?;
        // cabeça própria (`lm_head`, ou `language_model.lm_head` no Mistral 3) ou amarrada ao embedding
        let cabeca = match ["lm_head", "language_model.lm_head"].into_iter().find(|n| p.existe(&format!("{n}.weight"))) {
            Some(n) => lin(n, h)?,
            None => embedding.cabeca()?,
        };
        let (inv_freq, fator_rope) = cfg.frequencias();
        Ok(Self { norma_final: p.vetor(&format!("{base}.norm.weight"))?, embedding, cabeca, camadas, inv_freq, fator_rope, cache: cache_da_carga(), cfg })
    }

    /// `LlamaAttention.forward` (+ as variantes): GQA, RoPE, KV cache. `janela` = a da camada.
    #[allow(clippy::too_many_arguments)]
    fn atencao(
        &self,
        calc: &dyn Calculo,
        cam: &Camada,
        x: &[f32],
        t: usize,
        pos0: usize,
        janela: Option<usize>,
        kc: &mut Cache,
        vc: &mut Cache,
    ) -> Vec<f32> {
        let c = &self.cfg;
        let (nq, nkv, d) = (c.nq, c.nkv, c.d);
        let mut r = calc.lineares(x, t, &[&cam.q, &cam.k, &cam.v]).into_iter();
        let (mut q, mut k, mut v) = (r.next().unwrap(), r.next().unwrap(), r.next().unwrap());
        somar_bias(&mut q, cam.bias.q.as_ref());
        somar_bias(&mut k, cam.bias.k.as_ref());
        somar_bias(&mut v, cam.bias.v.as_ref());
        // Qwen3: RMSNorm em cada cabeça (o peso tem `head_dim` valores: a norma anda de cabeça em cabeça)
        if let Some(w) = &cam.norma_q {
            q = ops::rmsnorm(&q, w, c.eps);
        }
        if let Some(w) = &cam.norma_k {
            k = ops::rmsnorm(&k, w, c.eps);
        }
        if c.rope {
            ops::rope_cabecas(&mut q, t, nq, d, pos0, &self.inv_freq);
            ops::rope_cabecas(&mut k, t, nkv, d, pos0, &self.inv_freq);
            if self.fator_rope != 1.0 {
                q.iter_mut().for_each(|x| *x *= self.fator_rope);
                k.iter_mut().for_each(|x| *x *= self.fator_rope);
            }
        }
        if let Some((beta, contexto)) = c.llama4 {
            for (ti, linha) in q.chunks_mut(nq * d).enumerate() {
                let s = 1.0 + beta * (1.0 + ((pos0 + ti) / contexto) as f32).ln();
                linha.iter_mut().for_each(|x| *x *= s);
            }
        }
        kc.acrescentar(&k);
        vc.acrescentar(&v);
        let saida = atencao_cache(&q, t, pos0, (nq, nkv, d), kc, vc, janela, c.escala_atencao);
        let mut o = calc.linear(&saida, t, &cam.o);
        somar_bias(&mut o, cam.bias.o.as_ref());
        o
    }

    /// `LlamaMLP.forward`: baixo(silu(porta·x) ⊙ cima·x); no Granite híbrido, porta ‖ cima vêm de uma matriz só.
    fn mlp(&self, calc: &dyn Calculo, cam: &Camada, x: &[f32], t: usize) -> Vec<f32> {
        let (porta, cima, baixo) = match &cam.mlp {
            Mlp::Densa { porta, cima, baixo } => (porta, cima, baixo),
            Mlp::Especialistas { roteador, lista } => {
                let c = self.cfg.especialistas.as_ref().expect("camada esparsa sem a config dela");
                return especialistas(roteador, lista, c, x, t);
            }
        };
        let meio: Vec<f32> = match porta {
            Some(porta) => {
                let mut r = calc.lineares(x, t, &[porta, cima]).into_iter();
                let (mut g, mut u) = (r.next().unwrap(), r.next().unwrap());
                somar_bias(&mut g, cam.bias.porta.as_ref());
                somar_bias(&mut u, cam.bias.cima.as_ref());
                g.iter().zip(&u).map(|(a, b)| ops::silu(*a) * b).collect()
            }
            None => {
                let gu = calc.linear(x, t, cima); // [t, 2·meio]: a primeira metade é a porta
                let m = cima.saida / 2;
                gu.chunks(2 * m).flat_map(|l| l[..m].iter().zip(&l[m..]).map(|(a, b)| ops::silu(*a) * b).collect::<Vec<f32>>()).collect()
            }
        };
        let mut y = calc.linear(&meio, t, baixo);
        somar_bias(&mut y, cam.bias.baixo.as_ref());
        y
    }
}

impl ModeloLLM for Llama {
    fn descricao(&self) -> String {
        format!("{} · {} camadas · hidden {}", self.cfg.tipo, self.cfg.camadas, self.cfg.h)
    }
    fn hidden(&self) -> usize {
        self.cfg.h
    }
    fn tipos_camadas(&self) -> Vec<String> {
        self.cfg.janelas.iter().map(|j| if j.is_some() { "sliding_attention" } else { "full_attention" }.to_string()).collect()
    }

    fn formato_cache(&self) -> FormatoCache {
        self.cache
    }
    fn bytes_pesos(&self) -> usize {
        let camadas: usize = self.camadas.iter().map(|c| c.lineares().iter().map(|l| l.bytes()).sum::<usize>()).sum();
        camadas + self.embedding.bytes() + self.embedding.bytes_da_cabeca(&self.cabeca)
    }

    fn novo_estado_com(&self, cache: FormatoCache) -> Estado {
        Estado { posicao: 0, camadas: (0..self.cfg.camadas).map(|_| EstadoCamada::Kv { k: Cache::novo(cache), v: Cache::novo(cache) }).collect(), gpu: None }
    }

    fn forward(&self, calc: &dyn Calculo, tokens: &[u32], estado: &mut Estado, mut obs: Option<&mut dyn Observador>) -> Vec<f32> {
        let c = &self.cfg;
        let (h, t, eps) = (c.h, tokens.len(), c.eps);
        let (mut x, d_emb) = cronometrar(|| tokens.iter().flat_map(|&id| self.embedding.linha(id as usize)).collect::<Vec<f32>>());
        // a observação é a saída do `embed_tokens` (como no oficial); o Granite multiplica depois, no modelo
        if let Some(o) = obs.as_deref_mut() {
            o.camada(0, &ultima(&x, h), d_emb, &[]);
        }
        if c.mult_embedding != 1.0 {
            x.iter_mut().for_each(|v| *v *= c.mult_embedding);
        }
        let somar = |x: &mut Vec<f32>, y: &[f32]| {
            if c.mult_residual == 1.0 {
                ops::somar_em(x, y);
            } else {
                x.iter_mut().zip(y).for_each(|(a, b)| *a += b * c.mult_residual);
            }
        };
        for (i, (cam, est)) in self.camadas.iter().zip(estado.camadas.iter_mut()).enumerate() {
            let (_, d_op) = cronometrar(|| {
                let entrada = ops::rmsnorm(&x, &cam.norma_entrada, eps);
                let EstadoCamada::Kv { k, v } = est else { unreachable!("estado não casa com a camada") };
                let saida = self.atencao(calc, cam, &entrada, t, estado.posicao, c.janelas[i], k, v);
                somar(&mut x, &saida);
            });
            let (_, d_mlp) = cronometrar(|| {
                let entrada = ops::rmsnorm(&x, &cam.norma_pos_atencao, eps);
                let saida = self.mlp(calc, cam, &entrada, t);
                somar(&mut x, &saida);
            });
            if let Some(o) = obs.as_deref_mut() {
                o.camada(i + 1, &ultima(&x, h), d_op + d_mlp, &[("operador", d_op), ("mlp", d_mlp)]);
            }
        }
        estado.posicao += t;
        let fim = ops::rmsnorm(&ultima(&x, h), &self.norma_final, eps);
        let mut logits = calc.linear(&fim, 1, &self.cabeca);
        if c.escala_logits != 1.0 {
            logits.iter_mut().for_each(|l| *l /= c.escala_logits);
        }
        logits
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use serde_json::json;

    fn qwen3(extra: Value) -> Value {
        let mut c = json!({
            "model_type": "qwen3", "hidden_size": 64, "num_hidden_layers": 4, "num_attention_heads": 4,
            "num_key_value_heads": 2, "head_dim": 32, "rms_norm_eps": 1e-6, "rope_theta": 1000000.0
        });
        c.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        c
    }

    #[test]
    fn qwen3_janela_por_camada_como_a_config_oficial() {
        // sem `use_sliding_window`, a janela não vale (a `Qwen3Config` zera o `sliding_window`)
        let c = Cfg::ler(&qwen3(json!({ "sliding_window": 4096, "max_window_layers": 2 }))).unwrap();
        assert_eq!(c.janelas, vec![None; 4]);
        // com ela, as camadas de índice ≥ `max_window_layers`
        let c = Cfg::ler(&qwen3(json!({ "use_sliding_window": true, "sliding_window": 4096, "max_window_layers": 2 }))).unwrap();
        assert_eq!(c.janelas, vec![None, None, Some(4096), Some(4096)]);
        // `layer_types` explícito manda
        let tipos = json!(["sliding_attention", "full_attention", "full_attention", "sliding_attention"]);
        let c = Cfg::ler(&qwen3(json!({ "use_sliding_window": true, "sliding_window": 8, "layer_types": tipos }))).unwrap();
        assert_eq!(c.janelas, vec![Some(8), None, None, Some(8)]);
        assert!(c.normas_qk && !c.bias_atencao && !c.bias_mlp);
        assert!(Cfg::ler(&qwen3(json!({ "layer_types": ["full_attention"] }))).unwrap_err().to_string().contains("1 tipos"));
    }

    #[test]
    fn qwen3_moe_camadas_esparsas_e_roteador() {
        let moe = |extra: Value| {
            let mut c = qwen3(json!({ "model_type": "qwen3_moe", "num_experts": 8, "num_experts_per_tok": 2, "norm_topk_prob": true }));
            c.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            Cfg::ler(&c)
        };
        let c = moe(json!({})).unwrap();
        assert!(c.normas_qk && c.especialistas.as_ref().unwrap().esparsas == [true; 4]);
        let c = moe(json!({ "decoder_sparse_step": 2, "mlp_only_layers": [3] })).unwrap();
        assert_eq!(c.especialistas.unwrap().esparsas, [false, true, false, false]);
        assert!(moe(json!({ "num_experts_per_tok": 9 })).is_err() && moe(json!({ "decoder_sparse_step": 0 })).is_err());

        let ln = |v: f32| v.ln();
        let l = [ln(0.1), ln(0.4), ln(0.2), ln(0.3)];
        let perto = |v: Vec<(usize, f32)>, certo: &[(usize, f32)]| v.len() == certo.len() && v.iter().zip(certo).all(|(a, b)| a.0 == b.0 && (a.1 - b.1).abs() < 1e-6);
        assert!(perto(escolher_especialistas(&l, 2, false), &[(1, 0.4), (3, 0.3)]));
        assert!(perto(escolher_especialistas(&l, 2, true), &[(1, 4.0 / 7.0), (3, 3.0 / 7.0)]));
    }

    #[test]
    fn rope_linear_divide_as_frequencias() {
        let normal = Cfg::ler(&qwen3(json!({}))).unwrap().frequencias().0;
        let rp = json!({ "rope_parameters": { "rope_type": "linear", "factor": 4.0, "rope_theta": 1000000.0 } });
        let (linear, fator) = Cfg::ler(&qwen3(rp)).unwrap().frequencias();
        assert_eq!(fator, 1.0);
        for (a, b) in normal.iter().zip(&linear) {
            assert!((a / 4.0 - b).abs() <= 1e-7 * a.abs());
        }
    }

    #[test]
    fn bias_so_onde_a_classe_oficial_tem() {
        let manaca = json!({
            "model_type": "llama", "hidden_size": 64, "num_hidden_layers": 2, "num_attention_heads": 4,
            "num_key_value_heads": 2, "attention_bias": true, "mlp_bias": true
        });
        let c = Cfg::ler(&manaca).unwrap();
        assert!(c.bias_atencao && c.bias_mlp && !c.normas_qk);
        // a MLP do Qwen3 não tem bias, mesmo com `mlp_bias` no config
        let c = Cfg::ler(&qwen3(json!({ "attention_bias": true, "mlp_bias": true }))).unwrap();
        assert!(c.bias_atencao && !c.bias_mlp);
    }
}
