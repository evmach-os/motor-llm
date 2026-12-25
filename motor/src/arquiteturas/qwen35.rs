//! Qwen3.5 (só o decodificador de texto) — `referencias-modelos/Qwen3.5-0.8B/modeling_qwen3_5.py`.
//! Híbrido: 3 camadas de atenção LINEAR (Gated DeltaNet) para cada 1 de atenção completa com porta.
//! A torre de visão e a camada MTP (predição de vários tokens) existem no checkpoint e são ignoradas.
//! Vale para os tamanhos densos (0,8B · 2B · 4B · 9B · 27B): do 4B para cima há mais cabeças de valor que de
//! chave na atenção linear (16 × 32/48), e o 9B e o 27B têm cabeça de saída própria (`lm_head`).
//! Também lê o S5-nano (Maritaca, ajuste fino do 4B) e o Bonsai ternário da PrismML (`prism_hadamard_qwen35`:
//! MLX de 2 bits com a rotação de Hadamard embutida, desfeita na carga por `crate::mlx`).

use crate::comum::*;
use crate::formatos::Cache;
use crate::ops;
use crate::pesos::Pesos;
use anyhow::{Result, anyhow, bail};
use serde::Deserialize;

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
    linear_conv_kernel_dim: usize,
    linear_key_head_dim: usize,
    linear_num_key_heads: usize,
    linear_num_value_heads: usize,
    linear_value_head_dim: usize,
    rms_norm_eps: f32,
    rope_parameters: Rope,
}

/// `Qwen3_5GatedDeltaNet`
struct DeltaNet {
    in_qkv: Linear,
    in_z: Linear,
    in_b: Linear,
    in_a: Linear,
    out: Linear,
    /// `[canais, largura]` da convolução depthwise sobre q|k|v
    conv: Vec<f32>,
    a_log: Vec<f32>,
    dt_bias: Vec<f32>,
    /// `Qwen3_5RMSNormGated` (peso direto, não 1+w)
    norma: Vec<f32>,
}

/// `Qwen3_5Attention`: q_proj devolve Q e a PORTA juntos, por cabeça.
struct Atencao {
    q: Linear,
    k: Linear,
    v: Linear,
    o: Linear,
    q_norm: Vec<f32>,
    k_norm: Vec<f32>,
}

enum Misturador {
    Delta(DeltaNet),
    Atencao(Atencao),
}

struct Camada {
    misturador: Misturador,
    norma_entrada: Vec<f32>,
    norma_pos_atencao: Vec<f32>,
    gate: Linear,
    up: Linear,
    down: Linear,
}

impl Camada {
    fn lineares(&self) -> Vec<&Linear> {
        let mut ls = vec![&self.gate, &self.up, &self.down];
        match &self.misturador {
            Misturador::Delta(d) => ls.extend([&d.in_qkv, &d.in_z, &d.in_b, &d.in_a, &d.out]),
            Misturador::Atencao(a) => ls.extend([&a.q, &a.k, &a.v, &a.o]),
        }
        ls
    }
}

pub struct Qwen35 {
    cfg: Config,
    embedding: Embedding,
    /// cabeça de saída: amarrada ao embedding (compartilha a matriz bf16, sem cópia) até o 4B; própria no 9B e no 27B
    cabeca: Linear,
    camadas: Vec<Camada>,
    norma_final: Vec<f32>,
    inv_freq: Vec<f32>,
    /// dimensões giradas pelo RoPE parcial (as primeiras `rot` de cada cabeça)
    rot: usize,
    /// o formato do cache KV das camadas de atenção completa (o estado da atenção linear fica em f32)
    cache: FormatoCache,
}

/// `Qwen3_5RMSNorm` multiplica por (1 + w): guardamos já somado, e a norma vira a de sempre. O checkpoint
/// salvo pelo MLX já vem somado (o `sanitize` do mlx-lm soma 1 nessas normas ao converter do transformers).
fn norma_mais_um(p: &Pesos, nome: &str) -> Result<Vec<f32>> {
    let w = p.vetor(nome)?;
    Ok(if p.formato_mlx() { w } else { w.into_iter().map(|w| 1.0 + w).collect() })
}

impl Qwen35 {
    /// As variantes que o motor executa, conferidas só pelo `config.json` (antes de baixar os pesos).
    pub fn conferir(cfg_json: &serde_json::Value) -> Result<()> {
        Self::config(cfg_json).map(|_| ())
    }

    fn config(cfg_json: &serde_json::Value) -> Result<Config> {
        let cfg: Config =
            serde_json::from_value(cfg_json["text_config"].clone()).map_err(|e| anyhow!("config.json do Qwen3.5 fora do esperado: {e}"))?;
        let (nk, nv) = (cfg.linear_num_key_heads, cfg.linear_num_value_heads);
        if nk == 0 || nv % nk != 0 {
            bail!("Qwen3.5 com {nv} cabeças de valor para {nk} de chave na atenção linear: não é múltiplo");
        }
        if cfg.layer_types.len() != cfg.num_hidden_layers {
            bail!("Qwen3.5: {} tipos de camada para {} camadas", cfg.layer_types.len(), cfg.num_hidden_layers);
        }
        if let Some(outro) = cfg.layer_types.iter().find(|t| !matches!(t.as_str(), "linear_attention" | "full_attention")) {
            bail!("Qwen3.5 com camada '{outro}': não implementado");
        }
        Ok(cfg)
    }

    pub fn kv_por_camada(cfg_json: &serde_json::Value) -> Result<Vec<(usize, usize)>> {
        let c = Self::config(cfg_json)?;
        Ok(c.layer_types.iter().filter(|t| *t == "full_attention").map(|_| (c.num_key_value_heads, c.head_dim)).collect())
    }

    pub fn carregar(cfg_json: &serde_json::Value, p: &Pesos) -> Result<Self> {
        let cfg = Self::config(cfg_json)?;
        let h = cfg.hidden_size;
        let base = "model.language_model";
        let lin = |n: &str, entrada: usize| Linear::carregar(p, n, entrada);
        let mut camadas = Vec::new();
        for i in 0..cfg.num_hidden_layers {
            let pre = format!("{base}.layers.{i}");
            let misturador = match cfg.layer_types[i].as_str() {
                "linear_attention" => {
                    let a = format!("{pre}.linear_attn");
                    let vdim = cfg.linear_num_value_heads * cfg.linear_value_head_dim;
                    let pc = p.tensor(&format!("{a}.conv1d.weight"))?;
                    Misturador::Delta(DeltaNet {
                        in_qkv: lin(&format!("{a}.in_proj_qkv"), h)?,
                        in_z: lin(&format!("{a}.in_proj_z"), h)?,
                        in_b: lin(&format!("{a}.in_proj_b"), h)?,
                        in_a: lin(&format!("{a}.in_proj_a"), h)?,
                        out: lin(&format!("{a}.out_proj"), vdim)?,
                        conv: pc.dados,
                        a_log: p.vetor(&format!("{a}.A_log"))?,
                        dt_bias: p.vetor(&format!("{a}.dt_bias"))?,
                        norma: p.vetor(&format!("{a}.norm.weight"))?,
                    })
                }
                "full_attention" => {
                    let a = format!("{pre}.self_attn");
                    Misturador::Atencao(Atencao {
                        q: lin(&format!("{a}.q_proj"), h)?,
                        k: lin(&format!("{a}.k_proj"), h)?,
                        v: lin(&format!("{a}.v_proj"), h)?,
                        o: lin(&format!("{a}.o_proj"), cfg.num_attention_heads * cfg.head_dim)?,
                        q_norm: norma_mais_um(p, &format!("{a}.q_norm.weight"))?,
                        k_norm: norma_mais_um(p, &format!("{a}.k_norm.weight"))?,
                    })
                }
                outro => bail!("Qwen3.5: tipo de camada {outro}"),
            };
            let inter = p.tensor(&format!("{pre}.mlp.gate_proj.weight"))?.forma[0];
            camadas.push(Camada {
                misturador,
                norma_entrada: norma_mais_um(p, &format!("{pre}.input_layernorm.weight"))?,
                norma_pos_atencao: norma_mais_um(p, &format!("{pre}.post_attention_layernorm.weight"))?,
                gate: lin(&format!("{pre}.mlp.gate_proj"), h)?,
                up: lin(&format!("{pre}.mlp.up_proj"), h)?,
                down: lin(&format!("{pre}.mlp.down_proj"), inter)?,
            });
        }
        // RoPE parcial: gira só as primeiras `rot` dimensões, com frequências da dimensão `rot`
        // (diferente do LFM3/Gemma, que usam a progressão da cabeça inteira com cauda zerada).
        let rot = (cfg.head_dim as f64 * cfg.rope_parameters.partial_rotary_factor) as usize;
        let inv_freq = inv_freq_cauda_zerada(cfg.rope_parameters.rope_theta, rot, 1.0);
        let embedding = Embedding::carregar(p, &format!("{base}.embed_tokens"), h)?;
        let cabeca = if p.existe("lm_head.weight") { lin("lm_head", h)? } else { embedding.cabeca()? };
        Ok(Self {
            cabeca,
            embedding,
            norma_final: norma_mais_um(p, &format!("{base}.norm.weight"))?,
            camadas,
            inv_freq,
            rot,
            cache: cache_da_carga(),
            cfg,
        })
    }

    /// `Qwen3_5GatedDeltaNet.forward` com a regra delta recorrente (`torch_recurrent_gated_delta_rule`),
    /// token a token também no prefill — matematicamente igual à versão em blocos do oficial.
    fn delta(&self, calc: &dyn Calculo, dn: &DeltaNet, x: &[f32], t: usize, historico: &mut Vec<f32>, s: &mut [f32]) -> Vec<f32> {
        let c = &self.cfg;
        let (nk, nv, dk, dv) = (c.linear_num_key_heads, c.linear_num_value_heads, c.linear_key_head_dim, c.linear_value_head_dim);
        let (kdim, vdim) = (nk * dk, nv * dv);
        // cada cabeça de chave serve `rep` cabeças de valor seguidas (`repeat_interleave` de q e k no oficial)
        let rep = nv / nk;
        let canais = 2 * kdim + vdim;
        let largura = c.linear_conv_kernel_dim;

        // as quatro projeções leem a mesma entrada: uma chamada só
        let mut r = calc.lineares(x, t, &[&dn.in_qkv, &dn.in_z, &dn.in_b, &dn.in_a]).into_iter();
        let (mixed, z, b, a) = (r.next().unwrap(), r.next().unwrap(), r.next().unwrap(), r.next().unwrap()); // mixed: [t, q|k|v]

        // convolução causal depthwise sobre q|k|v + SiLU
        let mut seq = historico.clone();
        seq.extend_from_slice(&mixed);
        let mut qkv = ops::conv_causal(&seq, t, canais, &dn.conv, largura);
        qkv.iter_mut().for_each(|v| *v = ops::silu(*v));
        *historico = seq[seq.len() - (largura - 1) * canais..].to_vec();

        let escala = 1.0 / (dk as f32).sqrt();
        let mut saida = vec![0.0f32; t * vdim];
        for ti in 0..t {
            let linha = &qkv[ti * canais..(ti + 1) * canais];
            // q e k normalizados uma vez por cabeça de chave
            let mut qs = linha[..kdim].to_vec();
            let mut ks = linha[kdim..2 * kdim].to_vec();
            for (q, k) in qs.chunks_mut(dk).zip(ks.chunks_mut(dk)) {
                ops::l2norm(q, 1e-6);
                ops::l2norm(k, 1e-6);
                q.iter_mut().for_each(|x| *x *= escala);
            }
            for cab in 0..nv {
                let ck = cab / rep;
                let q = &qs[ck * dk..(ck + 1) * dk];
                let k = &ks[ck * dk..(ck + 1) * dk];
                let v = &linha[2 * kdim + cab * dv..2 * kdim + (cab + 1) * dv];

                let beta = ops::sigmoid(b[ti * nv + cab]);
                let g = -dn.a_log[cab].exp() * ops::softplus(a[ti * nv + cab] + dn.dt_bias[cab]);
                let decai = g.exp();

                // S: [dk][dv] desta cabeça
                let st = &mut s[cab * dk * dv..(cab + 1) * dk * dv];
                st.iter_mut().for_each(|x| *x *= decai);
                // kv_mem = Sᵀ·k ; delta = (v − kv_mem)·β ; S += k ⊗ delta ; out = Sᵀ·q
                let mut kv_mem = vec![0.0f32; dv];
                for (kk, &kval) in k.iter().enumerate() {
                    let lin = &st[kk * dv..(kk + 1) * dv];
                    kv_mem.iter_mut().zip(lin).for_each(|(m, sv)| *m += sv * kval);
                }
                let delta: Vec<f32> = v.iter().zip(&kv_mem).map(|(vv, m)| (vv - m) * beta).collect();
                let out = &mut saida[ti * vdim + cab * dv..ti * vdim + (cab + 1) * dv];
                for (kk, &kval) in k.iter().enumerate() {
                    let lin = &mut st[kk * dv..(kk + 1) * dv];
                    lin.iter_mut().zip(&delta).for_each(|(sv, d)| *sv += kval * d);
                }
                for (kk, &qval) in q.iter().enumerate() {
                    let lin = &st[kk * dv..(kk + 1) * dv];
                    out.iter_mut().zip(lin).for_each(|(o, sv)| *o += sv * qval);
                }
            }
        }
        // `Qwen3_5RMSNormGated`: RMSNorm por cabeça × SiLU(z)
        let mut normada = ops::rmsnorm(&saida, &dn.norma, c.rms_norm_eps);
        normada.iter_mut().zip(&z).for_each(|(o, zv)| *o *= ops::silu(*zv));
        calc.linear(&normada, t, &dn.out)
    }

    /// `Qwen3_5Attention.forward`: Q e porta saem juntos do q_proj; QK-norm (1+w); RoPE parcial; porta sigmoide.
    #[allow(clippy::too_many_arguments)]
    fn atencao(&self, calc: &dyn Calculo, at: &Atencao, x: &[f32], t: usize, pos0: usize, kc: &mut Cache, vc: &mut Cache) -> Vec<f32> {
        let c = &self.cfg;
        let (nq, nkv, d) = (c.num_attention_heads, c.num_key_value_heads, c.head_dim);
        let mut r = calc.lineares(x, t, &[&at.q, &at.k, &at.v]).into_iter();
        let (qg, k, v) = (r.next().unwrap(), r.next().unwrap(), r.next().unwrap()); // qg: [t, nq · 2d] — por cabeça, d de Q e d de porta
        let mut q = vec![0.0f32; t * nq * d];
        let mut porta = vec![0.0f32; t * nq * d];
        for (i, bloco) in qg.chunks(2 * d).enumerate() {
            q[i * d..(i + 1) * d].copy_from_slice(&bloco[..d]);
            porta[i * d..(i + 1) * d].copy_from_slice(&bloco[d..]);
        }
        let mut q = ops::rmsnorm(&q, &at.q_norm, c.rms_norm_eps);
        let mut k = ops::rmsnorm(&k, &at.k_norm, c.rms_norm_eps);
        for ti in 0..t {
            for cab in q[ti * nq * d..(ti + 1) * nq * d].chunks_mut(d) {
                ops::rope(&mut cab[..self.rot], pos0 + ti, &self.inv_freq);
            }
            for cab in k[ti * nkv * d..(ti + 1) * nkv * d].chunks_mut(d) {
                ops::rope(&mut cab[..self.rot], pos0 + ti, &self.inv_freq);
            }
        }
        kc.acrescentar(&k);
        vc.acrescentar(&v);
        let mut saida = atencao_cache(&q, t, pos0, (nq, nkv, d), kc, vc, None, 1.0 / (d as f32).sqrt());
        saida.iter_mut().zip(&porta).for_each(|(o, g)| *o *= ops::sigmoid(*g));
        calc.linear(&saida, t, &at.o)
    }
}

impl ModeloLLM for Qwen35 {
    fn descricao(&self) -> String {
        format!("qwen3_5 · {} camadas · hidden {}", self.cfg.num_hidden_layers, self.cfg.hidden_size)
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
        let c = &self.cfg;
        let canais = 2 * c.linear_num_key_heads * c.linear_key_head_dim + c.linear_num_value_heads * c.linear_value_head_dim;
        let camadas = self
            .camadas
            .iter()
            .map(|cam| match cam.misturador {
                Misturador::Delta(_) => EstadoCamada::Delta {
                    historico: vec![0.0; (c.linear_conv_kernel_dim - 1) * canais],
                    s: vec![0.0; c.linear_num_value_heads * c.linear_key_head_dim * c.linear_value_head_dim],
                },
                Misturador::Atencao(_) => EstadoCamada::Kv { k: Cache::novo(cache), v: Cache::novo(cache) },
            })
            .collect();
        Estado { posicao: 0, camadas, gpu: None }
    }

    fn forward(&self, calc: &dyn Calculo, tokens: &[u32], estado: &mut Estado, mut obs: Option<&mut dyn Observador>) -> Vec<f32> {
        let h = self.cfg.hidden_size;
        let t = tokens.len();
        let eps = self.cfg.rms_norm_eps;
        let (mut x, d_emb) = cronometrar(|| tokens.iter().flat_map(|&id| self.embedding.linha(id as usize)).collect::<Vec<f32>>());
        if let Some(o) = obs.as_deref_mut() {
            o.camada(0, &ultima(&x, h), d_emb, &[]);
        }
        for (i, (cam, est)) in self.camadas.iter().zip(estado.camadas.iter_mut()).enumerate() {
            let (_, d_op) = cronometrar(|| {
                let entrada = ops::rmsnorm(&x, &cam.norma_entrada, eps);
                let saida = match (&cam.misturador, est) {
                    (Misturador::Delta(dn), EstadoCamada::Delta { historico, s }) => self.delta(calc, dn, &entrada, t, historico, s),
                    (Misturador::Atencao(at), EstadoCamada::Kv { k, v }) => self.atencao(calc, at, &entrada, t, estado.posicao, k, v),
                    _ => unreachable!("estado não casa com a camada"),
                };
                ops::somar_em(&mut x, &saida);
            });
            let (_, d_mlp) = cronometrar(|| {
                let entrada = ops::rmsnorm(&x, &cam.norma_pos_atencao, eps);
                let mut r = calc.lineares(&entrada, t, &[&cam.gate, &cam.up]).into_iter();
                let (g, u) = (r.next().unwrap(), r.next().unwrap());
                let meio: Vec<f32> = g.iter().zip(&u).map(|(a, b)| ops::silu(*a) * b).collect();
                ops::somar_em(&mut x, &calc.linear(&meio, t, &cam.down));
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
