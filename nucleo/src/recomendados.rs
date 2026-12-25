//! Os modelos recomendados para rodar junto com o jogo, por faixa de memória: o que cada um faz bem e as
//! medidas desta máquina de referência nas tarefas de um NPC (`nucleo/examples/medir_npc.rs`). As medidas
//! vêm de `recomendados-medidas.json`, gerado da medição (ver `docs/PLANO_RECOMENDACOES.md`).

use crate::catalogo;
use crate::config::{ConfigModelo, FormatoCache, PrecisaoPesos};
use crate::nivel::Uso;
use serde::Serialize;
use serde_json::{Value, json};
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Faixa {
    /// ~1 GB: cabe ao lado de qualquer jogo
    Leve,
    /// ~2 a 5 GB
    Intermediaria,
    /// ~8 GB: os mais capazes que ainda dividem uma placa de 12 GB com o jogo
    Capaz,
}

pub struct Recomendado {
    pub repositorio: &'static str,
    pub nome: &'static str,
    pub familia: &'static str,
    pub faixa: Faixa,
    /// decisões em JSON · tradução · diálogo em português · imagem
    pub bom_para: &'static [&'static str],
    /// o que pesa a favor e contra, medido (uma ou duas frases)
    pub nota: &'static str,
    pub licenca: &'static str,
    /// a bateria das ferramentas internas (`nucleo/examples/medir_ferramentas.rs`): perguntas certas de 7 —
    /// usa a ferramenta certa (e nenhuma na saudação) e acerta; `None` = não medido
    pub ferramentas: Option<u8>,
}

/// A medição desta máquina (RTX 3080 Ti + Xeon E5-2680 v4 com 7 núcleos para as contas), por pasta e dispositivo.
const MEDIDAS: &str = include_str!("../recomendados-medidas.json");

pub const RECOMENDADOS: &[Recomendado] = &[
    Recomendado {
        repositorio: "Qwen/Qwen3.5-0.8B",
        nome: "Qwen3.5 0,8B",
        familia: "Alibaba",
        faixa: Faixa::Leve,
        bom_para: &["decisões em JSON", "tradução"],
        nota: "O menor: decide em JSON válido e traduz frases curtas, mas a fala sai confusa e às vezes fora da personagem.",
        licenca: "Apache 2.0",
        ferramentas: Some(4),
    },
    Recomendado {
        repositorio: "unsloth/Llama-3.2-1B-Instruct",
        nome: "Llama 3.2 1B",
        familia: "Meta",
        faixa: Faixa::Leve,
        bom_para: &["decisões em JSON"],
        nota: "O leve mais rápido na placa (decisão inteira em 1,4 s). Recusou traduzir uma frase com \"lâmina\", achando que era violência; a fala é simples.",
        licenca: "Llama 3.2 (cópia pública idêntica à da Meta)",
        ferramentas: Some(3),
    },
    Recomendado {
        repositorio: "ibm-granite/granite-4.0-1b",
        nome: "Granite 4.0 1B",
        familia: "IBM",
        faixa: Faixa::Leve,
        bom_para: &["decisões em JSON", "tradução"],
        nota: "Sozinho erra fatos simples (o próprio oficial diz que a capital do Brasil é São Paulo), mas com as ferramentas internas acertou as 7 perguntas da bateria — o melhor da faixa para decidir com contas, datas e busca.",
        licenca: "Apache 2.0",
        ferramentas: Some(7),
    },
    Recomendado {
        repositorio: "google/gemma-4-E2B-it",
        nome: "Gemma 4 E2B",
        familia: "Google",
        faixa: Faixa::Intermediaria,
        bom_para: &["decisões em JSON", "tradução", "diálogo em português", "imagem"],
        nota: "O padrão do motor: falas curtas e na personagem, boa tradução, enxerga imagens e quadros da tela. Roda inteiro na placa: decisão inteira em 0,4 s. A tabela por camada fica na RAM (~5 GB).",
        licenca: "Apache 2.0",
        ferramentas: Some(7),
    },
    Recomendado {
        repositorio: "nvidia/NVIDIA-Nemotron-3.5-Bolt-E2B-BF16",
        nome: "Nemotron 3.5 Bolt E2B",
        familia: "NVIDIA (sobre o Gemma 4)",
        faixa: Faixa::Intermediaria,
        bom_para: &["decisões em JSON", "tradução", "diálogo em português", "imagem"],
        nota: "O Gemma 4 E2B ajustado pela NVIDIA para ferramentas, JSON e personagens de jogo: mesma velocidade e memória. Na decisão medida, escolheu a reação mais sensata (chamar a guarda).",
        licenca: "NVIDIA Open Model (OpenMDW)",
        ferramentas: Some(7),
    },
    Recomendado {
        repositorio: "unsloth/Llama-3.2-3B-Instruct",
        nome: "Llama 3.2 3B",
        familia: "Meta",
        faixa: Faixa::Intermediaria,
        bom_para: &["decisões em JSON", "tradução", "diálogo em português"],
        nota: "Fala natural e na personagem, traduz bem. Na placa roda linear a linear: decisão inteira em ~2,7 s.",
        licenca: "Llama 3.2 (cópia pública idêntica à da Meta)",
        ferramentas: Some(5),
    },
    Recomendado {
        repositorio: "ibm-granite/granite-4.2-3b",
        nome: "Granite 4.2 3B",
        familia: "IBM",
        faixa: Faixa::Intermediaria,
        bom_para: &["decisões em JSON", "tradução"],
        nota: "Correto, mas prolixo, e às vezes fala da personagem na terceira pessoa. Decisão inteira em ~3,7 s na placa.",
        licenca: "Apache 2.0",
        ferramentas: Some(6),
    },
    Recomendado {
        repositorio: "mistralai/Ministral-3-3B-Instruct-2512-BF16",
        nome: "Ministral 3 3B",
        familia: "Mistral",
        faixa: Faixa::Intermediaria,
        bom_para: &["decisões em JSON", "tradução", "diálogo em português"],
        nota: "O mais criativo nas falas, mas prolixo e usa markdown (asteriscos). Decisão inteira em ~3,6 s na placa.",
        licenca: "Apache 2.0",
        ferramentas: Some(7),
    },
    Recomendado {
        repositorio: "Qwen/Qwen3.5-4B",
        nome: "Qwen3.5 4B",
        familia: "Alibaba",
        faixa: Faixa::Intermediaria,
        bom_para: &["decisões em JSON", "tradução"],
        nota: "Modelo geral (201 idiomas), não só de programação. Na medição, porém, saiu da personagem (a ferreira disse que vende ervas) e foi o mais lento da faixa na placa (~5,9 s).",
        licenca: "Apache 2.0",
        ferramentas: Some(6),
    },
    Recomendado {
        repositorio: "google/gemma-4-E4B-it",
        nome: "Gemma 4 E4B",
        familia: "Google",
        faixa: Faixa::Capaz,
        bom_para: &["decisões em JSON", "tradução", "diálogo em português", "imagem"],
        nota: "Respostas mais ricas que as do E2B, na personagem; enxerga imagens. Roda inteiro na placa: decisão inteira em 0,6 s. A tabela por camada fica na RAM (~8 GB).",
        licenca: "Apache 2.0",
        ferramentas: Some(7),
    },
    Recomendado {
        repositorio: "nvidia/NVIDIA-Nemotron-3.5-Bolt-E4B-BF16",
        nome: "Nemotron 3.5 Bolt E4B",
        familia: "NVIDIA (sobre o Gemma 4)",
        faixa: Faixa::Capaz,
        bom_para: &["decisões em JSON", "tradução", "diálogo em português", "imagem"],
        nota: "O Gemma 4 E4B ajustado pela NVIDIA para ferramentas, JSON e personagens de jogo: mesma velocidade e memória.",
        licenca: "NVIDIA Open Model (OpenMDW)",
        ferramentas: None,
    },
    Recomendado {
        repositorio: "Qwen/Qwen3.5-9B",
        nome: "Qwen3.5 9B",
        familia: "Alibaba",
        faixa: Faixa::Capaz,
        bom_para: &["decisões em JSON", "tradução", "diálogo em português"],
        nota: "Respostas firmes e boa tradução, mas ocupa 8,4 GB na placa e decide em ~4,7 s (roda linear a linear).",
        licenca: "Apache 2.0",
        ferramentas: None,
    },
];

fn medidas() -> &'static [Value] {
    static M: std::sync::OnceLock<Vec<Value>> = std::sync::OnceLock::new();
    M.get_or_init(|| serde_json::from_str(MEDIDAS).unwrap_or_default())
}

/// O pico de memória de um modelo de texto no dispositivo: o medido (em Q8) ou, sem medida, uma estimativa que erra para
/// mais. `tabela_no_disco`: a do Gemma 4 (ver `config::Tabela`). Na placa, os pesos contam nas duas memórias, como acontece nos modelos que rodam linear a linear.
pub fn uso(m: &catalogo::NoDisco, cfg: &ConfigModelo, tabela_no_disco: bool) -> Uso {
    /// o KV e a área de trabalho
    const TRABALHO: u64 = 300 << 20;
    /// o que a placa gasta além dos pesos contados pelo motor (medido: 2517 MiB na placa para 2310 MiB contados)
    const CONTEXTO: u64 = 210 << 20;
    let na_placa = cfg.dispositivo != "cpu";
    let q8 = cfg.precisao == PrecisaoPesos::Q8;
    let medida = |no_disco: bool| {
        medidas()
            .iter()
            .filter(|_| q8)
            .find(|x| x["modelo"] == m.nome.as_str() && x["dispositivo"] == if na_placa { "gpu:0" } else { "cpu" } && x["tabela_no_disco"].as_bool().unwrap_or(false) == no_disco)
            .and_then(|x| Some(Uso { vram: if na_placa { x["bytes_vram"].as_u64()? + CONTEXTO } else { 0 }, ram: x["bytes_ram"].as_u64()?, medido: true }))
    };
    if let Some(u) = medida(tabela_no_disco) {
        return u;
    }
    let formato = |b: u64| if q8 { b } else { cfg.precisao.motor().bytes(b / 34 * 32) };
    // o KV do TRABALHO é em f32: um cache compacto tira a diferença, numa conversa de 4 mil tokens (no máximo 2/3 dele)
    let trabalho = if cfg.cache == FormatoCache::F32 {
        TRABALHO
    } else {
        let kv = |c: FormatoCache| motor::bytes_do_cache(&m.pasta, c.motor(), 4096).unwrap_or(0);
        TRABALHO - kv(FormatoCache::F32).saturating_sub(kv(cfg.cache)).min(TRABALHO / 3 * 2)
    };
    let na_ram = medida(false).unwrap_or_else(|| {
        let pesos = formato(m.bytes_q8) + trabalho;
        let vram = if na_placa { pesos.saturating_sub(formato(m.especialistas_q8)) + CONTEXTO } else { 0 };
        Uso { vram, ram: pesos, medido: false }
    });
    let fora = if tabela_no_disco { formato(m.tabela_q8) } else { 0 };
    Uso { ram: na_ram.ram.saturating_sub(fora), medido: na_ram.medido && fora == 0, ..na_ram }
}

/// Para desempatar dentro de um nível: o que serve para mais tarefas e usa melhor as ferramentas.
pub fn preferencia(nome_pasta: &str) -> u32 {
    RECOMENDADOS
        .iter()
        .find(|r| catalogo::nome_do_repositorio(r.repositorio) == nome_pasta)
        .map_or(0, |r| 100 * r.bom_para.len() as u32 + u32::from(r.ferramentas.unwrap_or(0)))
}

/// Tempo da decisão inteira, em ms, de uma tarefa medida: o `total_ms` medido pelo motor; nas medidas antigas,
/// que não o têm, a estimativa 1º token + tokens ÷ velocidade.
fn tempo_total_ms(t: &Value) -> Option<f64> {
    if let Some(total) = t["total_ms"].as_f64().filter(|v| *v > 0.0) {
        return Some(total);
    }
    let (ttft, n, tps) = (t["ttft_ms"].as_f64()?, t["tokens_gerados"].as_f64()?, t["decode_tok_s"].as_f64()?);
    Some(ttft + if tps > 0.0 { n / tps * 1000.0 } else { 0.0 })
}

/// A medida de um dispositivo, resumida para a tela.
fn resumo(m: &Value) -> Value {
    if m.get("erro").is_some() {
        return json!({ "erro": m["erro"] });
    }
    let d = &m["decisao"];
    json!({
        "decisao_ms": tempo_total_ms(d),
        "primeiro_token_ms": d["ttft_ms"],
        "tok_s": d["decode_tok_s"],
        "json_valido": d["json_valido"],
        "decisao": d["texto"],
        "traducao": m["traducao"]["texto"],
        "fala": m["fala"]["texto"],
        "carga_s": m["carga_s"],
        "bytes_ram": m["bytes_ram"],
        "bytes_vram": m["bytes_vram"],
        "threads_cpu": m["threads_cpu"],
    })
}

/// Onde rodar junto com o jogo: na CPU só se a decisão inteira sair em até 2 s com metade dos núcleos (o jogo
/// fica com a placa inteira); senão na placa. Na máquina de referência (Xeon de 2016), nenhum chegou a 2 s
/// na CPU: o melhor foi o Qwen3.5 0,8B, com 7,2 s.
pub fn onde_rodar(cpu: &Value, gpu: &Value) -> &'static str {
    let ms = |v: &Value| v["decisao_ms"].as_f64().filter(|_| v.get("erro").is_none());
    match (ms(cpu), ms(gpu)) {
        (Some(c), _) if c <= 2000.0 => "cpu",
        (_, Some(_)) => "gpu",
        (Some(_), None) => "cpu",
        _ => "gpu",
    }
}

/// A lista para a tela: os recomendados com as medidas e se já estão nesta máquina.
pub fn listar(pasta_modelos: &Path) -> Vec<Value> {
    let medidas: Vec<Value> = serde_json::from_str(MEDIDAS).unwrap_or_default();
    let medida = |pasta: &str, disp: &str| {
        medidas.iter().find(|m| m["modelo"] == pasta && m["dispositivo"] == disp).map(resumo).unwrap_or(Value::Null)
    };
    RECOMENDADOS
        .iter()
        .map(|r| {
            let nome_pasta = catalogo::nome_do_repositorio(r.repositorio);
            // baixado: pela tela (a origem diz o repositório) ou copiado à mão para uma pasta com o nome dele
            let deste = |p: &str| catalogo::ler_pasta(&pasta_modelos.join(p)).is_some_and(|m| m.repositorio.is_empty() || m.repositorio.eq_ignore_ascii_case(r.repositorio));
            let (pasta, baixado) = if deste(nome_pasta) {
                (nome_pasta.to_string(), true)
            } else {
                let p = crate::huggingface::pasta_para(r.repositorio, pasta_modelos);
                let b = deste(&p);
                (p, b)
            };
            let (cpu, gpu) = (medida(nome_pasta, "cpu"), medida(nome_pasta, "gpu:0"));
            json!({
                "repositorio": r.repositorio,
                "nome": r.nome,
                "familia": r.familia,
                "faixa": r.faixa,
                "bom_para": r.bom_para,
                "nota": r.nota,
                "licenca": r.licenca,
                "ferramentas": r.ferramentas,
                "pasta": pasta,
                "baixado": baixado,
                "onde": onde_rodar(&cpu, &gpu),
                "cpu": cpu,
                "gpu": gpu,
            })
        })
        .collect()
}

/// O dispositivo recomendado para um modelo baixado (pela pasta), se ele é um dos recomendados e foi medido.
pub fn dispositivo_recomendado(nome_pasta: &str) -> Option<&'static str> {
    let medidas: Vec<Value> = serde_json::from_str(MEDIDAS).ok()?;
    let r = RECOMENDADOS.iter().find(|r| catalogo::nome_do_repositorio(r.repositorio) == nome_pasta)?;
    let nome = catalogo::nome_do_repositorio(r.repositorio);
    let medida = |disp: &str| medidas.iter().find(|m| m["modelo"] == nome && m["dispositivo"] == disp).map(resumo).unwrap_or(Value::Null);
    let (cpu, gpu) = (medida("cpu"), medida("gpu:0"));
    (!cpu.is_null() || !gpu.is_null()).then(|| onde_rodar(&cpu, &gpu))
}
