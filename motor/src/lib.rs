//! Motor de inferência próprio, em Rust. Arquiteturas: LFM3 (Liquid), Qwen3.5, Gemma 4.
//!
//! - `pesos`        — safetensors (um ou vários arquivos), bf16/f32 → f32 e tensores inteiros crus
//! - `ops`          — operações de referência em CPU
//! - `comum`        — linear (f32 ou quantizada), embedding, estado, atenção, contrato `ModeloLLM`
//! - `formatos`     — Q6, cache KV em f32/bf16/Q8/Q6, conferência das combinações e contas de memória
//! - `arquiteturas` — uma por arquivo, escolhida pelo `model_type` do `config.json`
//!
//! A GPU (cutile) entra implementando `comum::Calculo`, conferida contra a CPU.

pub mod arquiteturas;
pub mod comum;
pub mod formatos;
pub mod imagem;
pub mod mlx;
#[cfg(all(feature = "cutile", feature = "cuda"))]
compile_error!("escolha UM backend de GPU: a feature `cuda` (nativo) ou `cutile` (estudo, Linux)");

#[cfg(feature = "cutile")]
pub mod gpu;
/// GPU nativa (driver CUDA + kernels próprios).
#[cfg(feature = "cuda")]
#[path = "cuda.rs"]
pub mod gpu;
pub mod ops;
pub mod pesos;
pub mod precisao;
#[cfg(feature = "cutile")]
pub mod residente;
pub mod template;
pub mod triposr;

/// Sem backend de GPU neste build: o tipo existe só para o contrato `Calculo::gpu()` compilar, e não tem
/// valor (`gpu()` sempre devolve `None`).
#[cfg(not(any(feature = "cutile", feature = "cuda")))]
pub mod gpu {
    pub enum Gpu {}
}

use anyhow::{Result, anyhow};
use std::path::{Path, PathBuf};
use tokenizers::Tokenizer;

pub use arquiteturas::carregar;
pub use comum::{FormatoCache, Precisao, com_cache};

/// Carrega o modelo com os pesos densos em `precisao` (Q8 e Q6 convertem bf16/f32 na carga; o QAT fica como é) e o
/// cache KV em f32. Outro formato de cache: [`com_cache`] em volta.
pub fn carregar_com(pasta: &Path, precisao: Precisao) -> Result<Box<dyn comum::ModeloLLM>> {
    comum::com_precisao(precisao, || carregar(pasta))
}

/// O modelo da pasta aceita os pesos em `pesos` e o cache KV em `cache`? Só lê o `config.json`; a carga confere de novo.
pub fn conferir_formatos(pasta: &Path, pesos: Precisao, cache: FormatoCache) -> Result<()> {
    formatos::conferir(&config(pasta)?, pesos, cache)
}

/// Bytes do cache KV de uma conversa de `posicoes` tokens neste modelo, no formato `cache`.
pub fn bytes_do_cache(pasta: &Path, cache: FormatoCache, posicoes: u64) -> Result<u64> {
    formatos::bytes_cache(&config(pasta)?, cache, posicoes)
}

fn config(pasta: &Path) -> Result<serde_json::Value> {
    ler_json(&pasta.join("config.json")).ok_or_else(|| anyhow!("{}: sem um config.json que dê para ler", pasta.display()))
}

/// Como [`carregar_com`], com a tabela por camada (Gemma 4) no disco em vez de na RAM.
pub fn carregar_com_tabela_no_disco(pasta: &Path, precisao: Precisao) -> Result<Box<dyn comum::ModeloLLM>> {
    comum::com_tabela_no_disco(true, || carregar_com(pasta, precisao))
}

/// O modelo padrão dos testes e exemplos: o da pasta de dados do portable (`MOTOR_MODELO` muda).
pub const PASTA_PADRAO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../portable/dados/modelos/gemma-4-E2B-it");

pub fn pasta_modelo() -> PathBuf {
    std::env::var("MOTOR_MODELO").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(PASTA_PADRAO))
}

/// `cpu` (referência), `gpu` (a primeira placa) ou `gpu:N`. Padrão: `MOTOR_DISPOSITIVO`, senão `cpu`.
pub fn dispositivo(nome: Option<&str>) -> Result<(String, Box<dyn comum::Calculo + Send>)> {
    let nome = nome.map(String::from).unwrap_or_else(|| std::env::var("MOTOR_DISPOSITIVO").unwrap_or_else(|_| "cpu".into()));
    if nome == "cpu" {
        return Ok((nome, Box::new(comum::Cpu)));
    }
    let indice: u32 = match nome.as_str() {
        "gpu" => 0,
        n => match n.strip_prefix("gpu:").and_then(|i| i.parse().ok()) {
            Some(i) => i,
            None => anyhow::bail!("dispositivo desconhecido: {n} (cpu | gpu | gpu:N)"),
        },
    };
    #[cfg(feature = "cuda")]
    return Ok((format!("gpu:{indice}"), Box::new(gpu::Gpu::novo(indice)?)));
    #[cfg(feature = "cutile")]
    return Ok((format!("gpu:{indice}"), Box::new(gpu::Gpu::novo()?)));
    #[cfg(not(any(feature = "cuda", feature = "cutile")))]
    anyhow::bail!("este build não tem GPU (placa {indice} pedida)")
}

/// Uma placa que o backend de GPU deste build enxerga.
#[derive(Clone, Debug)]
pub struct InfoPlaca {
    pub indice: u32,
    pub nome: String,
    pub vram_total: u64,
    pub vram_livre: u64,
    /// ex.: `sm_86`
    pub arquitetura: String,
}

/// As placas utilizáveis por este build (vazio sem backend de GPU ou sem driver).
pub fn placas() -> Vec<InfoPlaca> {
    #[cfg(feature = "cuda")]
    return gpu::placas();
    #[cfg(not(feature = "cuda"))]
    Vec::new()
}

/// Só para testes: simula a placa cheia a partir de agora (toda alocação nova falha; `false` = normal).
#[doc(hidden)]
pub fn simular_placa_cheia(cheia: bool) {
    #[cfg(feature = "cuda")]
    gpu::CHEIA.store(cheia, std::sync::atomic::Ordering::Relaxed);
    #[cfg(not(feature = "cuda"))]
    let _ = cheia;
}

/// Mantém a placa deste `Calculo` acordada (nada na CPU).
pub fn cutucar(calc: &dyn comum::Calculo) {
    #[cfg(feature = "cuda")]
    if let Some(g) = calc.gpu() {
        let _ = g.cutucar();
    }
    #[cfg(not(feature = "cuda"))]
    let _ = calc;
}

/// Quanto da memória da placa os pesos deste `Calculo` ocupam (0 na CPU).
pub fn bytes_na_placa(calc: &dyn comum::Calculo) -> u64 {
    #[cfg(feature = "cuda")]
    return calc.gpu().map(|g| g.bytes()).unwrap_or(0);
    #[cfg(not(feature = "cuda"))]
    {
        let _ = calc;
        0
    }
}

/// Primeiro forward descartável: na GPU sobe os pesos e compila os kernels (JIT), para o primeiro
/// pedido de verdade não pagar isso. Devolve quanto levou.
pub fn aquecer(m: &dyn comum::ModeloLLM, calc: &dyn comum::Calculo) -> std::time::Duration {
    let t = std::time::Instant::now();
    let mut e = m.novo_estado();
    let _ = m.forward(calc, &[1, 2], &mut e, None);
    let _ = m.forward(calc, &[3], &mut e, None);
    t.elapsed()
}

pub fn tokenizador(pasta: &Path) -> Result<Tokenizer> {
    Tokenizer::from_file(pasta.join("tokenizer.json")).map_err(|e| anyhow!("tokenizer.json: {e}"))
}

fn ler_json(p: &Path) -> Option<serde_json::Value> {
    std::fs::read_to_string(p).ok().and_then(|s| serde_json::from_str(&s).ok())
}

/// Ids que encerram a geração: os de `config.json` (raiz ou `text_config`), de `generation_config.json`
/// e o `eos_token` do `tokenizer_config.json` (no Qwen3.5, só ali aparece o `<|im_end|>` do fim de turno).
pub fn tokens_de_fim(pasta: &Path, tok: &Tokenizer) -> Vec<u32> {
    let mut ids = Vec::new();
    let mut juntar = |v: &serde_json::Value| match v {
        serde_json::Value::Number(n) => ids.extend(n.as_u64().map(|x| x as u32)),
        serde_json::Value::Array(a) => ids.extend(a.iter().filter_map(|x| x.as_u64().map(|x| x as u32))),
        _ => {}
    };
    if let Some(c) = ler_json(&pasta.join("config.json")) {
        juntar(&c["eos_token_id"]);
        juntar(&c["text_config"]["eos_token_id"]);
    }
    if let Some(g) = ler_json(&pasta.join("generation_config.json")) {
        juntar(&g["eos_token_id"]);
    }
    if let Some(t) = ler_json(&pasta.join("tokenizer_config.json")) {
        let eos = match &t["eos_token"] {
            serde_json::Value::String(s) => Some(s.clone()),
            serde_json::Value::Object(o) => o.get("content").and_then(|c| c.as_str()).map(String::from),
            _ => None,
        };
        ids.extend(eos.and_then(|e| tok.token_to_id(&e)));
    }
    ids.sort();
    ids.dedup();
    ids
}

/// Mensagem do usuário no formato de chat DO MODELO: renderiza o `chat_template.jinja` dele (o mesmo
/// arquivo que o transformers usa), com `add_generation_prompt`. Cada modelo novo traz o seu formato.
pub fn prompt_chat(pasta: &Path, texto: &str) -> Result<String> {
    prompt_conversa(pasta, None, &[("user".to_string(), texto.to_string())])
}

/// A conversa inteira (mensagem de sistema opcional + turnos `(papel, conteudo)`) pelo template do modelo.
pub fn prompt_conversa(pasta: &Path, system: Option<&str>, turnos: &[(String, String)]) -> Result<String> {
    let mut mensagens = Vec::new();
    if let Some(s) = system.filter(|s| !s.trim().is_empty()) {
        mensagens.push(serde_json::json!({ "role": "system", "content": s }));
    }
    for (papel, conteudo) in turnos {
        mensagens.push(serde_json::json!({ "role": papel, "content": conteudo }));
    }
    template::Template::carregar(pasta)?.render(&serde_json::Value::Array(mensagens), None, false, true)
}
