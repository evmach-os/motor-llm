//! Os modelos que o motor conhece: os suportados (para baixar) e os que estão na pasta de modelos.

use serde::Serialize;
use std::path::{Path, PathBuf};

/// Um modelo suportado, baixável do Hugging Face.
pub struct Conhecido {
    pub repositorio: &'static str,
    pub descricao: &'static str,
    /// tamanho aproximado do download, para a tela avisar antes
    pub bytes_aprox: u64,
    /// aparece na tela mesmo sem estar baixado (o padrão); os outros só depois de baixados — o resto vem das
    /// recomendações e da busca do Hugging Face
    pub sempre_listar: bool,
}

pub const CONHECIDOS: &[Conhecido] = &[
    Conhecido {
        repositorio: "google/gemma-4-E2B-it",
        descricao: "Gemma 4 E2B — o padrão: texto e imagem, raciocínio, ferramentas. Apache 2.0",
        bytes_aprox: 10_250_000_000,
        sempre_listar: true,
    },
    Conhecido {
        repositorio: "Qwen/Qwen3.5-0.8B",
        descricao: "Qwen3.5 0,8B — pequeno e rápido; só texto. Apache 2.0",
        bytes_aprox: 1_750_000_000,
        sempre_listar: false,
    },
    Conhecido {
        repositorio: "LiquidAI/LFM3-1.7B",
        descricao: "LFM3 1,7B — híbrido convolução + atenção; só texto. Licença LFM: uso comercial só abaixo de US$ 10 mi/ano",
        bytes_aprox: 3_500_000_000,
        sempre_listar: false,
    },
    Conhecido {
        repositorio: "google/gemma-4-E2B-it-qat-mobile-transformers",
        descricao: "Gemma 4 E2B QAT — pesos de 2/4/8 bits; só texto (estudo de quantização). Apache 2.0",
        bytes_aprox: 3_400_000_000,
        sempre_listar: false,
    },
];

/// O nome de um modelo é a pasta (o que vem depois da barra no repositório).
pub fn nome_do_repositorio(repo: &str) -> &str {
    repo.rsplit('/').next().unwrap_or(repo)
}

/// O que um modelo aceita.
#[derive(Clone, Debug, Default, Serialize, PartialEq)]
pub struct Capacidades {
    pub texto: bool,
    pub imagem: bool,
    pub audio: bool,
    pub video: bool,
    pub pensamento: bool,
    pub ferramentas: bool,
    pub json: bool,
}

/// `origem.json` na pasta de cada modelo baixado pelo motor: de onde veio (repositório e versão), se o
/// download terminou e o resultado do teste que roda depois dele. Viaja junto com a pasta.
pub const ORIGEM: &str = "origem.json";

pub fn ler_origem(pasta: &Path) -> Option<serde_json::Value> {
    ler_json(&pasta.join(ORIGEM)).filter(|v| v.is_object())
}

pub fn gravar_origem(pasta: &Path, v: &serde_json::Value) -> std::io::Result<()> {
    let tmp = pasta.join(format!("{ORIGEM}.tmp"));
    std::fs::write(&tmp, serde_json::to_vec_pretty(v).unwrap_or_default())?;
    std::fs::rename(tmp, pasta.join(ORIGEM))
}

/// Acrescenta/troca campos no `origem.json` (cria se não existe).
pub fn atualizar_origem(pasta: &Path, f: impl FnOnce(&mut serde_json::Map<String, serde_json::Value>)) -> std::io::Result<()> {
    let mut v = ler_origem(pasta).unwrap_or_else(|| serde_json::json!({}));
    if let Some(m) = v.as_object_mut() {
        f(m);
    }
    gravar_origem(pasta, &v)
}

/// De qual repositório é a pasta: `None` = a pasta não existe; `Some("")` = ocupada por um modelo de origem
/// desconhecida (copiado à mão).
pub fn repositorio_da_pasta(pasta: &Path) -> Option<String> {
    if !pasta.is_dir() {
        return None;
    }
    if let Some(r) = ler_origem(pasta).and_then(|o| o["repositorio"].as_str().map(String::from)) {
        return Some(r);
    }
    let nome = pasta.file_name()?.to_string_lossy().to_string();
    Some(CONHECIDOS.iter().find(|c| nome_do_repositorio(c.repositorio) == nome).map(|c| c.repositorio.to_string()).unwrap_or_default())
}

/// Download pela metade: sobrou `.parcial`, ou o `origem.json` ainda não marcou como completo.
fn incompleta(pasta: &Path) -> bool {
    ler_origem(pasta).is_some_and(|o| o["completo"] == false)
        || std::fs::read_dir(pasta).map(|it| it.filter_map(|e| e.ok()).any(|e| e.file_name().to_string_lossy().ends_with(".parcial"))).unwrap_or(false)
}

/// Um modelo na pasta de modelos (ou só conhecido, se ainda não foi baixado).
#[derive(Clone, Debug, Serialize)]
pub struct NoDisco {
    pub nome: String,
    pub repositorio: String,
    pub descricao: String,
    pub pasta: PathBuf,
    pub baixado: bool,
    pub arquitetura: String,
    pub bytes_disco: u64,
    pub bytes_aprox: u64,
    /// os pesos em Q8, na memória
    pub bytes_q8: u64,
    /// a parte que a opção "tabela no disco" tira da RAM (já contada em `bytes_q8`)
    pub tabela_q8: u64,
    /// os especialistas (MoE): ficam só na RAM, mesmo com o modelo na placa (já contados em `bytes_q8`)
    pub especialistas_q8: u64,
    pub contexto_max: u32,
    pub capacidades: Capacidades,
    /// o teste depois do download (`origem.json`): {ok, quando, resposta, erro, dispositivo, decode_tok_s}
    pub teste: Option<serde_json::Value>,
}

fn ler_json(p: &Path) -> Option<serde_json::Value> {
    std::fs::read_to_string(p).ok().and_then(|s| serde_json::from_str(&s).ok())
}

/// Arquiteturas que o motor executa (o `model_type` do `config.json`).
pub fn arquitetura_suportada(tipo: &str) -> bool {
    motor::arquiteturas::SUPORTADAS.contains(&tipo)
}

/// O que cada arquitetura aceita NESTE motor (não o que o modelo oficial aceita).
pub fn capacidades(arquitetura: &str, cfg: &serde_json::Value) -> Capacidades {
    let tem_visao = cfg.get("vision_config").is_some_and(|v| !v.is_null());
    match arquitetura {
        "gemma4" => Capacidades {
            texto: true,
            imagem: tem_visao && crate::multimodal::IMAGEM_DISPONIVEL,
            audio: false,
            video: tem_visao && crate::multimodal::IMAGEM_DISPONIVEL,
            pensamento: true,
            ferramentas: true,
            json: true,
        },
        // o Bonsai ternário (PrismML) é um Qwen3.5 4B em MLX de 2 bits: o texto, sem a torre de visão
        "qwen3_5" | "prism_hadamard_qwen35" => Capacidades { texto: true, pensamento: true, json: true, ferramentas: true, ..Default::default() },
        // LFM3-VL: por enquanto só o texto (a torre de visão dele ainda não está no motor)
        "lfm3" | "lfm3_vl" => Capacidades { texto: true, pensamento: true, json: true, ..Default::default() },
        // família do Llama: cada uma com o seu formato de chamada (`ferramentas.rs`; o Llama 3 em JSON no texto)
        "llama" | "granite" | "granitemoehybrid" | "mistral3" => Capacidades { texto: true, json: true, ferramentas: true, ..Default::default() },
        // Qwen3 denso: `<tool_call>` (JSON no Qwen3 oficial, XML `<function=…>` no Tucano 3) e `<think>`; o
        // pensamento depende do template — `ler_pasta_agora` desliga quando o do modelo nunca abre `<think>`
        "qwen3" | "qwen3_moe" => Capacidades { texto: true, pensamento: true, json: true, ferramentas: true, ..Default::default() },
        _ => Capacidades::default(),
    }
}

/// O template de chat do modelo (o `chat_template.jinja` ou, nos repositórios mais antigos, o `chat_template` do
/// `tokenizer_config.json`), como texto.
pub(crate) fn fonte_do_template(pasta: &Path) -> Option<String> {
    std::fs::read_to_string(pasta.join("chat_template.jinja")).ok().or_else(|| {
        let tk = ler_json(&pasta.join("tokenizer_config.json"))?;
        match &tk["chat_template"] {
            serde_json::Value::String(s) => Some(s.clone()),
            // lista de templates com nome: o `default`
            serde_json::Value::Array(a) => a.iter().find(|t| t["name"] == "default").and_then(|t| t["template"].as_str()).map(String::from),
            _ => None,
        }
    })
}

/// O que o template do modelo deixa usar, sobre as capacidades da arquitetura:
/// - ferramentas só se o template recebe `tools` (o Manacá, Llama em Alpaca-PT, não recebe: as ferramentas nunca
///   chegariam ao modelo);
/// - no Qwen3, pensamento só se o template escreve `<think>` em algum lugar (o Qwen3 com `enable_thinking`, o
///   Tucano 3 Think na abertura da resposta). O do Tucano 3 Instruct só procura `</think>` para descartá-lo.
fn ajustar_pelo_template(c: &mut Capacidades, arquitetura: &str, fonte: Option<&str>) {
    let Some(f) = fonte else { return };
    if !f.contains("tools") {
        c.ferramentas = false;
    }
    if matches!(arquitetura, "qwen3" | "qwen3_moe") {
        c.pensamento = f.contains("<think>");
    }
}

/// Bits por peso no arquivo: o do MLX, o do tipo declarado, ou 4 quando já vem quantizado de outro jeito (assim a conta
/// da memória erra para mais).
fn bits_por_peso(cfg: &serde_json::Value) -> u64 {
    if let Some(b) = cfg["quantization"]["bits"].as_u64().filter(|b| (1..=32).contains(b)) {
        return b;
    }
    if !cfg["quantization_config"].is_null() {
        return 4;
    }
    let tipo = [&cfg["dtype"], &cfg["torch_dtype"], &cfg["text_config"]["dtype"]].into_iter().find_map(|t| t.as_str()).unwrap_or_default();
    if tipo == "float32" { 32 } else { 16 }
}

/// O tamanho em Q8 (34 bytes a cada 32 pesos) de um arquivo com `bits` por peso.
fn em_q8(bytes: u64, bits: u64) -> u64 {
    crate::huggingface::memoria_q8(bytes * 8 / bits)
}

/// Os formatos dos pesos e do cache que a tela oferece para este modelo; `motivo` diz por que um deles não serve aqui.
pub fn formatos(cfg: &serde_json::Value) -> serde_json::Value {
    use serde_json::{Value, json};
    use crate::config::{FormatoCache, PrecisaoPesos};
    let motivo = |p: PrecisaoPesos, c: FormatoCache| motor::formatos::conferir(cfg, p.motor(), c.motor()).err().map(|e| format!("{e:#}")).unwrap_or_default();
    let pesos: Vec<Value> = PrecisaoPesos::disponiveis().into_iter().map(|p| json!({ "valor": p.nome(), "motivo": motivo(p, FormatoCache::F32) })).collect();
    let cache: Vec<Value> = FormatoCache::disponiveis().into_iter().map(|c| json!({ "valor": c.nome(), "motivo": motivo(PrecisaoPesos::Q8, c) })).collect();
    json!({ "pesos": pesos, "cache": cache })
}

pub(crate) fn contexto_max(cfg: &serde_json::Value) -> u32 {
    let v = cfg.get("text_config").and_then(|t| t.get("max_position_embeddings")).or_else(|| cfg.get("max_position_embeddings"));
    v.and_then(|v| v.as_u64()).unwrap_or(0) as u32
}

/// Uma pasta de modelo: lê o `config.json` e soma os pesos. Guardado por 3 s (o estado do motor é consultado
/// a cada segundo pela tela e a cada `Saude` do gRPC).
type CachePastas = std::collections::HashMap<PathBuf, (std::time::Instant, Option<NoDisco>)>;
static CACHE_PASTAS: std::sync::Mutex<Option<CachePastas>> = std::sync::Mutex::new(None);

/// Esquece a leitura guardada da pasta (depois de baixar, testar ou remover: a tela vê na hora).
pub fn esquecer_pasta(pasta: &Path) {
    if let Some(m) = CACHE_PASTAS.lock().unwrap().as_mut() {
        m.remove(pasta);
    }
}

pub fn ler_pasta(pasta: &Path) -> Option<NoDisco> {
    use std::collections::HashMap;
    use std::time::{Duration, Instant};
    let mut g = CACHE_PASTAS.lock().unwrap();
    let mapa = g.get_or_insert_with(HashMap::new);
    if let Some((t, v)) = mapa.get(pasta)
        && t.elapsed() < Duration::from_secs(3)
    {
        return v.clone();
    }
    let v = ler_pasta_agora(pasta);
    mapa.insert(pasta.to_path_buf(), (Instant::now(), v.clone()));
    v
}

fn ler_pasta_agora(pasta: &Path) -> Option<NoDisco> {
    // pastas ocultas (temporárias de ferramentas) não são modelos
    if pasta.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')) {
        return None;
    }
    let cfg = ler_json(&pasta.join("config.json"))?;
    let arquitetura = cfg["model_type"].as_str().unwrap_or_default().to_string();
    if !arquitetura_suportada(&arquitetura) || !pasta.join("tokenizer.json").exists() || incompleta(pasta) {
        return None;
    }
    // só os pesos que o modelo usa (o índice), não cópias em outro formato na mesma pasta
    let bytes_disco: u64 =
        motor::pesos::arquivos_de_pesos(pasta).ok()?.iter().filter_map(|f| pasta.join(f).metadata().ok().map(|m| m.len())).sum();
    if bytes_disco == 0 {
        return None; // download pela metade
    }
    let nome = pasta.file_name()?.to_string_lossy().to_string();
    let conhecido = CONHECIDOS.iter().find(|c| nome_do_repositorio(c.repositorio) == nome);
    let origem = ler_origem(pasta);
    let mut capacidades = capacidades(&arquitetura, &cfg);
    ajustar_pelo_template(&mut capacidades, &arquitetura, fonte_do_template(pasta).as_deref());
    let repositorio = origem.as_ref().and_then(|o| o["repositorio"].as_str().map(String::from));
    // o que a pessoa ajustou ao adicionar vale por cima
    let meu = crate::cadastro::texto_na_pasta(pasta);
    let mut contexto = contexto_max(&cfg);
    if let Some(m) = &meu {
        if !m.habilidades.iter().any(|h| h == "visao") {
            (capacidades.imagem, capacidades.video) = (false, false);
        }
        if m.contexto > 0 && (contexto == 0 || m.contexto < contexto) {
            contexto = m.contexto;
        }
    }
    let apontado = meu.as_ref().filter(|m| m.local());
    let nome = apontado.map_or(nome, |m| m.id.clone());
    Some(NoDisco {
        descricao: match (conhecido, &repositorio) {
            _ if meu.is_some() => meu.as_ref().map(|m| m.descricao()).unwrap_or_default(),
            (Some(c), _) => c.descricao.to_string(),
            (None, Some(_)) => format!("baixado do Hugging Face ({arquitetura})"),
            (None, None) => format!("modelo local ({arquitetura})"),
        },
        repositorio: repositorio.or_else(|| conhecido.map(|c| c.repositorio.to_string())).unwrap_or_default(),
        teste: match apontado {
            Some(m) => m.teste.clone(),
            None => origem.and_then(|o| o.get("teste").cloned()),
        },
        bytes_aprox: conhecido.map(|c| c.bytes_aprox).unwrap_or(bytes_disco),
        bytes_q8: em_q8(bytes_disco, bits_por_peso(&cfg)),
        tabela_q8: if arquitetura == "gemma4" { motor::pesos::tabela_por_camada(pasta).map_or(0, |t| em_q8(t.bytes, 16)) } else { 0 },
        especialistas_q8: em_q8(motor::arquiteturas::llama::pesos_dos_especialistas(&cfg) * 2, 16),
        nome,
        pasta: pasta.to_path_buf(),
        baixado: true,
        capacidades,
        contexto_max: contexto,
        arquitetura,
        bytes_disco,
    })
}

fn faltando(nome: &str, repositorio: &str, descricao: &str, pasta: PathBuf, bytes_aprox: u64) -> NoDisco {
    NoDisco {
        nome: nome.to_string(),
        repositorio: repositorio.to_string(),
        descricao: descricao.to_string(),
        pasta,
        baixado: false,
        arquitetura: String::new(),
        bytes_disco: 0,
        bytes_aprox,
        bytes_q8: em_q8(bytes_aprox, 16),
        tabela_q8: 0,
        especialistas_q8: 0,
        contexto_max: 0,
        capacidades: Capacidades::default(),
        teste: None,
    }
}

/// Um modelo que não está nesta máquina, só pelo nome (a memória dele vem da tabela de medidas).
pub fn ausente(nome: &str) -> NoDisco {
    faltando(nome, "", "", PathBuf::new(), 0)
}

/// O repositório de onde baixar um modelo que ainda não está completo no disco: um dos conhecidos, ou o que o
/// `origem.json` de um download interrompido diz.
pub fn repositorio_para_baixar(pasta_modelos: &Path, nome: &str) -> Option<String> {
    CONHECIDOS
        .iter()
        .find(|c| nome_do_repositorio(c.repositorio) == nome)
        .map(|c| c.repositorio.to_string())
        .or_else(|| ler_origem(&pasta_modelos.join(nome)).and_then(|o| o["repositorio"].as_str().map(String::from)))
}

/// Os baixados (qualquer pasta com um modelo suportado) + os conhecidos que faltam baixar + os downloads do
/// Hugging Face interrompidos (para continuar de onde pararam).
pub fn listar(pasta_modelos: &Path) -> Vec<NoDisco> {
    let pastas: Vec<PathBuf> = std::fs::read_dir(pasta_modelos)
        .map(|it| it.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.is_dir()).collect())
        .unwrap_or_default();
    let mut lista: Vec<NoDisco> = pastas.iter().filter_map(|p| ler_pasta(p)).collect();
    // os apontados pela pessoa, que ficam nas pastas dela; o que sumiu de lá aparece como faltando
    for m in crate::cadastro::textos_apontados() {
        let pasta = PathBuf::from(&m.caminho);
        lista.push(ler_pasta(&pasta).unwrap_or_else(|| {
            let bytes = m.partes.iter().map(|p| p.bytes).sum();
            faltando(&m.id, "", &format!("não achei mais os arquivos em {}", m.caminho), pasta, bytes)
        }));
    }
    for c in CONHECIDOS.iter().filter(|c| c.sempre_listar) {
        let nome = nome_do_repositorio(c.repositorio);
        if !lista.iter().any(|m| m.nome == nome) {
            lista.push(faltando(nome, c.repositorio, c.descricao, pasta_modelos.join(nome), c.bytes_aprox));
        }
    }
    for p in &pastas {
        let nome = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if lista.iter().any(|m| m.nome == nome) || nome.starts_with('.') {
            continue;
        }
        if let Some(o) = ler_origem(p)
            && let Some(repo) = o["repositorio"].as_str()
        {
            let bytes = o["bytes_download"].as_u64().unwrap_or(0);
            lista.push(faltando(&nome, repo, "download interrompido: baixe de novo para continuar de onde parou", p.clone(), bytes));
        }
    }
    // os conhecidos na ordem da lista; os outros depois, por nome
    let ordem = |n: &str| CONHECIDOS.iter().position(|c| nome_do_repositorio(c.repositorio) == n).unwrap_or(usize::MAX);
    lista.sort_by(|a, b| ordem(&a.nome).cmp(&ordem(&b.nome)).then(a.nome.cmp(&b.nome)));
    lista
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn estima_os_pesos_em_q8() {
        let q8 = |cfg: serde_json::Value| em_q8(3200, bits_por_peso(&cfg));
        assert_eq!(q8(serde_json::json!({ "dtype": "bfloat16" })), 1700);
        assert_eq!(q8(serde_json::json!({ "text_config": { "dtype": "float32" } })), 850);
        assert_eq!(q8(serde_json::json!({ "quantization": { "bits": 2 } })), 13_600);
        assert_eq!(q8(serde_json::json!({ "quantization_config": {}, "dtype": "bfloat16" })), 6800);
    }

    #[test]
    fn o_template_limita_ferramentas_e_pensamento() {
        let cfg = serde_json::json!({});
        // Tucano 3 Instruct: recebe ferramentas, só descarta `</think>`
        let mut c = capacidades("qwen3", &cfg);
        ajustar_pelo_template(&mut c, "qwen3", Some("{% if tools %}<tools>{% endif %}{% if '</think>' in content %}{% endif %}"));
        assert!(c.ferramentas && c.json && !c.pensamento);
        // Qwen3 oficial / Tucano 3 Think: abre `<think>`
        let mut c = capacidades("qwen3", &cfg);
        ajustar_pelo_template(&mut c, "qwen3", Some("{% for tool in tools %}{% endfor %}{{ '<think>\\n' }}"));
        assert!(c.ferramentas && c.pensamento);
        // Manacá (Llama em Alpaca-PT): o template não recebe ferramentas
        let mut c = capacidades("llama", &cfg);
        ajustar_pelo_template(&mut c, "llama", Some("### Instrução:\n{{ messages[0].content }}"));
        assert!(c.texto && c.json && !c.ferramentas);
        // sem template legível, fica o da arquitetura
        let mut c = capacidades("qwen3", &cfg);
        ajustar_pelo_template(&mut c, "qwen3", None);
        assert_eq!(c, capacidades("qwen3", &cfg));
    }
}
