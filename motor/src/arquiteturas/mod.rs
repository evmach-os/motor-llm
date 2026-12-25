//! Uma arquitetura por arquivo (a família do Llama — Llama, Granite, Ministral 3, Qwen3 — num arquivo só). Para suportar um modelo novo: implementar `ModeloLLM` aqui, pôr o código
//! oficial de referência em `referencias-modelos/<modelo>/` e acrescentar o `model_type` em `carregar`.

pub mod gemma4;
pub mod lfm3;
pub mod llama;
pub mod qwen35;

use crate::comum::ModeloLLM;
use crate::pesos::Pesos;
use anyhow::{Result, bail};
use std::path::Path;

/// As arquiteturas que o motor executa (o `model_type` do `config.json`).
pub const SUPORTADAS: &[&str] =
    &["gemma4", "qwen3_5", "lfm3", "llama", "granite", "granitemoehybrid", "mistral3", "qwen3", "qwen3_moe", "lfm3_vl", "prism_hadamard_qwen35"];

/// Confere, só pelo `config.json` (sem os pesos), se o motor executa o modelo — a mesma regra que `carregar`
/// aplica. Serve para avisar ANTES de baixar gigabytes que não vão rodar. O erro diz o porquê, em português.
pub fn conferir(cfg: &serde_json::Value) -> Result<()> {
    let tipo = cfg["model_type"].as_str().unwrap_or_default();
    if tipo.is_empty() {
        bail!("o config.json não diz a arquitetura (model_type)");
    }
    if !SUPORTADAS.contains(&tipo) {
        bail!("arquitetura '{tipo}' não suportada (suportadas: {})", SUPORTADAS.join(", "));
    }
    conferir_pesos(cfg, tipo)?;
    match tipo {
        "lfm3" | "lfm3_vl" => lfm3::Lfm3::conferir(cfg),
        "qwen3_5" | "prism_hadamard_qwen35" => qwen35::Qwen35::conferir(cfg),
        "gemma4" => gemma4::Gemma4::conferir(cfg),
        _ => llama::Llama::conferir(cfg),
    }
}

/// `(cabeças de K/V, largura da cabeça)` de cada camada com cache KV próprio, pelo `config.json`. As de convolução e as
/// recorrentes (LFM3, Qwen3.5) e as que leem o cache de outra (Gemma 4) não entram.
pub fn kv_por_camada(cfg: &serde_json::Value) -> Result<Vec<(usize, usize)>> {
    match cfg["model_type"].as_str().unwrap_or_default() {
        "lfm3" | "lfm3_vl" => lfm3::Lfm3::kv_por_camada(cfg),
        "qwen3_5" | "prism_hadamard_qwen35" => qwen35::Qwen35::kv_por_camada(cfg),
        "gemma4" => gemma4::Gemma4::kv_por_camada(cfg),
        _ => llama::Llama::kv_por_camada(cfg),
    }
}

/// O motor lê os pesos ORIGINAIS em bf16 e quantiza ele mesmo (Q8 ou Q6). Checkpoint já quantizado por outra
/// ferramenta (FP8, GPTQ, AWQ, bitsandbytes…) tem outros tensores — só o QAT do Gemma e o MLX "affine" de 2, 4
/// ou 8 bits (`crate::mlx`, desempacotado na carga) são lidos. Serve também para o resumo do `config.json` que
/// a busca do Hugging Face devolve.
pub fn conferir_pesos(cfg: &serde_json::Value, tipo: &str) -> Result<()> {
    if crate::mlx::ConfigMlx::ler(cfg)?.is_some() {
        return Ok(());
    }
    if tipo == "prism_hadamard_qwen35" {
        bail!("Bonsai sem a quantização do MLX no config.json: não implementado");
    }
    if let Some(q) = cfg.get("quantization_config").filter(|q| !q.is_null()) {
        let qat_gemma = tipo == "gemma4" && q.get("module_quant_configs").is_some();
        if !qat_gemma {
            let metodo = q["quant_method"].as_str().or_else(|| q["format"].as_str()).unwrap_or("desconhecido");
            bail!("pesos já quantizados ({metodo}): o motor precisa dos pesos originais em bf16 e quantiza ele mesmo");
        }
        return Ok(());
    }
    let texto = cfg.get("text_config").unwrap_or(cfg);
    let dtype = [cfg.get("dtype"), cfg.get("torch_dtype"), texto.get("dtype"), texto.get("torch_dtype")].into_iter().flatten().find_map(|v| v.as_str());
    if let Some(d) = dtype
        && d != "bfloat16"
    {
        bail!("pesos em {d}: o motor lê pesos em bfloat16");
    }
    Ok(())
}

/// `model_type` do `config.json` → arquitetura.
pub fn carregar(pasta: &Path) -> Result<Box<dyn ModeloLLM>> {
    let cfg: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(pasta.join("config.json"))?)?;
    conferir(&cfg)?;
    crate::formatos::conferir(&cfg, crate::comum::precisao_da_carga(), crate::comum::cache_da_carga())?;
    let p = Pesos::abrir(pasta)?;
    Ok(match cfg["model_type"].as_str().unwrap_or_default() {
        "lfm3" | "lfm3_vl" => Box::new(lfm3::Lfm3::carregar(&cfg, &p)?),
        "qwen3_5" | "prism_hadamard_qwen35" => Box::new(qwen35::Qwen35::carregar(&cfg, &p)?),
        "gemma4" => Box::new(gemma4::Gemma4::carregar(&cfg, &p)?),
        _ => Box::new(llama::Llama::carregar(&cfg, &p)?),
    })
}
