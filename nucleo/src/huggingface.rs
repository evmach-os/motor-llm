//! Busca de modelos no Hugging Face e a conferência ANTES de baixar: pelos arquivos do repositório, pelo
//! formato dos pesos e pelo `config.json`, com as mesmas regras do carregamento
//! (`motor::arquiteturas::conferir`). Ninguém baixa 10 GB para descobrir no fim que o modelo não roda.
//!
//! API pública do Hugging Face. O token pessoal (opcional, para modelos de acesso restrito) vai só para o
//! huggingface.co: nunca para outro endereço, nem nos redirecionamentos para a CDN (o ureq não repassa o
//! `Authorization` ao seguir um redirecionamento).

use crate::catalogo;
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

pub const SITE: &str = "https://huggingface.co";

/// Os campos que a busca pede ao Hugging Face (`expand[]`).
const CAMPOS: &str = "expand%5B%5D=config&expand%5B%5D=gated&expand%5B%5D=safetensors&expand%5B%5D=downloads\
&expand%5B%5D=likes&expand%5B%5D=lastModified&expand%5B%5D=tags&expand%5B%5D=siblings&expand%5B%5D=sha";

/// Quantos resultados a busca devolve.
pub const MAX_RESULTADOS: usize = 40;

/// O que a conferência concluiu sobre um modelo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Veredito {
    /// roda neste motor e cabe nesta máquina
    Roda,
    /// não roda neste motor (o motivo diz por quê)
    NaoRoda,
    /// roda, mas é maior que a memória desta máquina
    NaoCabe,
    /// acesso restrito: precisa do token do Hugging Face (Configurações)
    PrecisaToken,
    /// acesso restrito: o token não tem acesso (aceitar os termos na página do modelo)
    SemAcesso,
    /// não deu para conferir agora (rede)
    Indeterminado,
}

/// Um modelo do Hugging Face, já conferido.
#[derive(Clone, Debug, Serialize)]
pub struct Achado {
    pub repositorio: String,
    /// `model_type` (vazio se o repositório não diz)
    pub arquitetura: String,
    pub downloads: u64,
    pub curtidas: u64,
    pub atualizado: String,
    pub licenca: String,
    pub restrito: bool,
    pub parametros: u64,
    /// tamanho dos pesos para baixar
    pub bytes_download: u64,
    /// estimativa da memória em Q8 (≈ 1,0625 byte por parâmetro)
    pub bytes_memoria: u64,
    pub veredito: Veredito,
    pub motivo: String,
    /// onde caberia: `gpu:N`, `cpu` ou vazio
    pub onde: String,
    pub onde_texto: String,
    /// a pasta que o modelo recebe em `dados\modelos`
    pub pasta: String,
    pub baixado: bool,
    /// a versão (commit) conferida: o download baixa exatamente esta
    #[serde(skip)]
    pub sha: String,
}

/// O que a conferência precisa saber da máquina.
#[derive(Clone, Debug, Default)]
pub struct Maquina {
    pub ram_total: u64,
    /// (`gpu:N`, nome, VRAM total)
    pub placas: Vec<(String, String, u64)>,
    pub preferido: String,
}

impl Maquina {
    pub fn desta() -> Self {
        Self {
            ram_total: crate::sistema::memoria().total,
            placas: crate::sistema::placas()
                .into_iter()
                .map(|p| (format!("gpu:{}", p.indice), p.nome.replace("NVIDIA GeForce ", ""), p.vram_total))
                .collect(),
            preferido: crate::sistema::dispositivo_preferido(),
        }
    }
}

/// Em GB de 1024³, como a tela mostra a memória (a RTX 3080 Ti tem "12 GB").
fn gb(b: u64) -> String {
    format!("{:.1} GB", b as f64 / (1u64 << 30) as f64).replace('.', ",")
}

/// Q8 = blocos de 32 int8 + 1 escala f16: 34 bytes a cada 32 pesos.
pub fn memoria_q8(parametros: u64) -> u64 {
    parametros * 34 / 32
}

/// Onde o modelo caberia em Q8, com folga para o KV e a área de trabalho. A estimativa é pessimista: conta
/// também o que o motor não leva para a placa (embedding, torre de visão).
pub fn onde_cabe(bytes_memoria: u64, m: &Maquina) -> (String, String) {
    const FOLGA_PLACA: u64 = 1_500_000_000;
    const FOLGA_RAM: u64 = 4_000_000_000;
    let mut placas = m.placas.clone();
    placas.sort_by_key(|p| (p.0 != m.preferido, std::cmp::Reverse(p.2)));
    for (id, nome, total) in &placas {
        if bytes_memoria + FOLGA_PLACA <= *total {
            return (id.clone(), format!("cabe na {nome} (≈{} de {})", gb(bytes_memoria), gb(*total)));
        }
    }
    if bytes_memoria + FOLGA_RAM <= m.ram_total {
        let motivo = if placas.is_empty() { "sem placa compatível" } else { "não cabe nas placas" };
        return ("cpu".into(), format!("{motivo}: roda na CPU, pela RAM (≈{} de {}), bem mais devagar", gb(bytes_memoria), gb(m.ram_total)));
    }
    (String::new(), format!("≈{} em Q8: maior que a RAM desta máquina ({})", gb(bytes_memoria), gb(m.ram_total)))
}

/// `dono/nome`: letras, números, `-`, `_` e `.`, sem `..` (o nome vira pasta).
pub fn repositorio_valido(r: &str) -> bool {
    let partes: Vec<&str> = r.split('/').collect();
    partes.len() == 2
        && partes.iter().all(|p| {
            (1..=96).contains(&p.len())
                && p.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
                && !p.starts_with(['.', '-'])
                && !p.contains("..")
        })
}

/// O que a pessoa digitou → o repositório, se for um (`dono/nome` ou o endereço da página).
pub fn como_repositorio(texto: &str) -> Option<String> {
    let t = texto.trim().trim_end_matches('/');
    let t = t.strip_prefix(SITE).map(|r| r.trim_start_matches('/')).unwrap_or(t);
    let t = t.split(['?', '#']).next().unwrap_or_default();
    // https://huggingface.co/dono/nome/tree/main → dono/nome
    let r = t.split('/').take(2).collect::<Vec<_>>().join("/");
    (repositorio_valido(&r) && (t == r || t.starts_with(&format!("{r}/")))).then_some(r)
}

pub(crate) fn codificar(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn agente() -> &'static ureq::Agent {
    static A: OnceLock<ureq::Agent> = OnceLock::new();
    A.get_or_init(|| {
        ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_recv_response(Some(Duration::from_secs(30)))
            .timeout_recv_body(Some(Duration::from_secs(60)))
            .user_agent("motor-llm (prototipo)")
            .build()
            .into()
    })
}

/// GET no Hugging Face; o token só vai se o endereço é do huggingface.co. Devolve (status, corpo). Uma
/// falha de rede (conexão que não abriu, resposta cortada) tenta de novo uma vez; status HTTP não.
pub fn obter(url: &str, token: Option<&str>) -> Result<(u16, String), String> {
    obter_uma_vez(url, token).or_else(|_| {
        std::thread::sleep(Duration::from_millis(500));
        obter_uma_vez(url, token)
    })
}

fn obter_uma_vez(url: &str, token: Option<&str>) -> Result<(u16, String), String> {
    let mut req = agente().get(url);
    if let Some(t) = token.filter(|t| !t.is_empty())
        && url.starts_with(&format!("{SITE}/"))
    {
        req = req.header("Authorization", &format!("Bearer {t}"));
    }
    let resp = req.call().map_err(|e| format!("o Hugging Face não respondeu ({e}); confira a internet"))?;
    let status = resp.status().as_u16();
    let corpo = resp.into_body().with_config().limit(64 * 1024 * 1024).read_to_string().map_err(|e| e.to_string())?;
    Ok((status, corpo))
}

/// Só o começo de um arquivo (o cabeçalho dos pesos), sem baixar o resto.
pub fn comeco(url: &str, token: Option<&str>, bytes: u64) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let mut req = agente().get(url).header("Range", &format!("bytes=0-{}", bytes.saturating_sub(1)));
    if let Some(t) = token.filter(|t| !t.is_empty())
        && url.starts_with(&format!("{SITE}/"))
    {
        req = req.header("Authorization", &format!("Bearer {t}"));
    }
    let resp = req.call().map_err(|e| format!("o Hugging Face não respondeu ({e}); confira a internet"))?;
    match resp.status().as_u16() {
        200 | 206 => {}
        401 | 403 => return Err(SEM_ACESSO.into()),
        s => return Err(format!("o Hugging Face respondeu {s} ao ler o arquivo")),
    }
    let mut b = Vec::new();
    // quem ignora o Range manda o arquivo inteiro: para aqui
    resp.into_body().into_reader().take(bytes).read_to_end(&mut b).map_err(|e| format!("a leitura do arquivo parou no meio: {e}"))?;
    Ok(b)
}

const SEM_ACESSO: &str = "acesso restrito: aceite os termos na página do modelo e configure o token do Hugging Face em Configurações";

/// O que o Hugging Face sabe do repositório: versão, etiquetas, arquivos.
pub fn ficha(repo: &str, token: Option<&str>) -> Result<Value, String> {
    match json(&format!("{SITE}/api/models/{repo}?{CAMPOS}"), token)? {
        (200, v) if v.is_object() => Ok(v),
        (401 | 404, _) => Err(format!("não achei {repo} no Hugging Face (confira o nome; repositório privado precisa do token)")),
        (s, _) => Err(format!("o Hugging Face respondeu {s} ao procurar {repo}")),
    }
}

/// O `config.json` de um modelo que `detalhar` acabou de conferir.
pub fn config_conferida(a: &Achado) -> Option<Value> {
    cache_config().lock().unwrap().get(&format!("{}@{}", a.repositorio, a.sha)).cloned()
}

fn json(url: &str, token: Option<&str>) -> Result<(u16, Value), String> {
    let (s, corpo) = obter(url, token)?;
    Ok((s, serde_json::from_str(&corpo).unwrap_or(Value::Null)))
}

/// O dono do token (`whoami`), para conferir o token antes de guardar.
pub fn dono_do_token(token: &str) -> Result<String, String> {
    match json(&format!("{SITE}/api/whoami-v2"), Some(token))? {
        (200, v) => Ok(v["name"].as_str().unwrap_or("?").to_string()),
        (401, _) => Err("o Hugging Face recusou este token (confira se copiou inteiro e se não foi apagado)".into()),
        (s, _) => Err(format!("o Hugging Face respondeu {s} ao conferir o token")),
    }
}

/// A pasta que o repositório recebe: o nome dele; `dono--nome` se outra origem já usa esse nome.
pub fn pasta_para(repo: &str, pasta_modelos: &Path) -> String {
    let nome = catalogo::nome_do_repositorio(repo);
    match catalogo::repositorio_da_pasta(&pasta_modelos.join(nome)) {
        None => nome.to_string(),
        Some(r) if r.eq_ignore_ascii_case(repo) => nome.to_string(),
        Some(_) => repo.replacen('/', "--", 1),
    }
}

/// Os `config.json` já lidos, por repositório@versão (a busca repetida não baixa de novo).
fn cache_config() -> &'static Mutex<HashMap<String, Value>> {
    static C: OnceLock<Mutex<HashMap<String, Value>>> = OnceLock::new();
    C.get_or_init(Default::default)
}

/// Primeira peneira, só com o que a busca devolve: arquivos, resumo do config, formato dos pesos.
/// `true` = passou e precisa da conferência completa pelo `config.json`.
fn peneirar(v: &Value, pasta_modelos: &Path) -> (Achado, bool) {
    let repositorio = v["id"].as_str().unwrap_or_default().to_string();
    let cfg = &v["config"];
    let arquitetura = cfg["model_type"].as_str().unwrap_or_default().to_string();
    let arquivos: Vec<&str> = v["siblings"].as_array().map(|a| a.iter().filter_map(|s| s["rfilename"].as_str()).collect()).unwrap_or_default();
    let na_raiz = |f: &dyn Fn(&str) -> bool| arquivos.iter().any(|a| !a.contains('/') && f(a));
    let st = &v["safetensors"];
    let parametros = st["total"].as_u64().unwrap_or(0);
    let pasta = pasta_para(&repositorio, pasta_modelos);
    let baixado = catalogo::ler_pasta(&pasta_modelos.join(&pasta)).is_some_and(|m| m.repositorio.eq_ignore_ascii_case(&repositorio));
    let licenca = v["tags"]
        .as_array()
        .and_then(|t| t.iter().filter_map(|x| x.as_str()).find_map(|x| x.strip_prefix("license:")))
        .unwrap_or_default()
        .to_string();
    let mut a = Achado {
        downloads: v["downloads"].as_u64().unwrap_or(0),
        curtidas: v["likes"].as_u64().unwrap_or(0),
        atualizado: v["lastModified"].as_str().unwrap_or_default().to_string(),
        restrito: v["gated"].as_str().is_some() || v["gated"].as_bool() == Some(true),
        // com o índice e uma cópia no formato da Mistral (`consolidated`), o motor baixa só os pesos do índice
        bytes_download: if arquivos.contains(&"consolidated.safetensors") && arquivos.contains(&"model.safetensors.index.json") {
            parametros * 2
        } else {
            st["totalFileSize"].as_u64().unwrap_or(parametros * 2)
        },
        bytes_memoria: memoria_q8(parametros),
        veredito: Veredito::NaoRoda,
        motivo: String::new(),
        onde: String::new(),
        onde_texto: String::new(),
        sha: v["sha"].as_str().unwrap_or("main").to_string(),
        licenca,
        parametros,
        arquitetura,
        repositorio,
        pasta,
        baixado,
    };
    let tem_safetensors = na_raiz(&|f| f.ends_with(".safetensors"));
    let motivo = if !tem_safetensors && arquivos.iter().any(|f| f.ends_with(".gguf")) {
        Some("só tem GGUF (formato do llama.cpp): o motor lê os pesos originais em safetensors".to_string())
    } else if !tem_safetensors && arquivos.iter().any(|f| f.ends_with(".onnx")) {
        Some("só tem ONNX: o motor lê os pesos originais em safetensors".to_string())
    } else if !na_raiz(&|f| f == "config.json") {
        Some("sem config.json: não é um modelo de linguagem no formato do transformers".to_string())
    } else if a.arquitetura.is_empty() {
        Some("o repositório não diz a arquitetura (model_type)".to_string())
    } else if !motor::arquiteturas::SUPORTADAS.contains(&a.arquitetura.as_str()) {
        Some(format!("arquitetura '{}' não suportada (suportadas: {})", a.arquitetura, motor::arquiteturas::SUPORTADAS.join(", ")))
    } else if let Err(e) = motor::arquiteturas::conferir_pesos(cfg, &a.arquitetura) {
        Some(e.to_string())
    } else if !tem_safetensors {
        Some("sem pesos em safetensors".to_string())
    } else if !na_raiz(&|f| f == "tokenizer.json") {
        Some("sem tokenizer.json: o motor precisa do tokenizador no formato do tokenizers".to_string())
    } else {
        // pesos predominantemente fora de bf16 (o QAT do Gemma tem inteiros: a conferência completa decide)
        let por_tipo = st["parameters"].as_object();
        let bf16 = por_tipo.and_then(|p| p.get("BF16")).and_then(|x| x.as_u64()).unwrap_or(0);
        let qat = cfg.get("quantization_config").is_some_and(|q| !q.is_null());
        match por_tipo.and_then(|p| p.iter().max_by_key(|(_, n)| n.as_u64().unwrap_or(0))) {
            Some((tipo, _)) if !qat && parametros > 0 && bf16 * 2 < parametros => Some(format!("pesos em {tipo}: o motor lê pesos em bfloat16")),
            _ => None,
        }
    };
    match motivo {
        Some(m) => {
            a.motivo = m;
            (a, false)
        }
        None => (a, true),
    }
}

/// Conferência completa: lê o `config.json` (com o token, se houver) e aplica as regras do carregamento.
fn conferir(a: &mut Achado, token: Option<&str>, maquina: &Maquina) {
    let chave = format!("{}@{}", a.repositorio, a.sha);
    let guardado = cache_config().lock().unwrap().get(&chave).cloned();
    let cfg = match guardado {
        Some(c) => c,
        None => match json(&format!("{SITE}/{}/resolve/{}/config.json", a.repositorio, a.sha), token) {
            Ok((200, c)) if c.is_object() => {
                cache_config().lock().unwrap().insert(chave, c.clone());
                c
            }
            Ok((401, _)) if a.restrito && token.is_none() => {
                a.veredito = Veredito::PrecisaToken;
                a.motivo = "acesso restrito: configure o token do Hugging Face em Configurações".into();
                return;
            }
            Ok((401 | 403, _)) if a.restrito => {
                a.veredito = Veredito::SemAcesso;
                a.motivo = format!("acesso restrito: aceite os termos em {SITE}/{} com a conta do token", a.repositorio);
                return;
            }
            Ok((s, _)) => {
                a.veredito = Veredito::Indeterminado;
                a.motivo = format!("o Hugging Face respondeu {s} ao ler o config.json");
                return;
            }
            Err(e) => {
                a.veredito = Veredito::Indeterminado;
                a.motivo = e;
                return;
            }
        },
    };
    if let Err(e) = motor::arquiteturas::conferir(&cfg) {
        a.veredito = Veredito::NaoRoda;
        a.motivo = e.to_string();
        return;
    }
    let (onde, texto) = onde_cabe(a.bytes_memoria, maquina);
    a.veredito = if onde.is_empty() { Veredito::NaoCabe } else { Veredito::Roda };
    a.motivo = if onde.is_empty() { texto.clone() } else { String::new() };
    a.onde = onde;
    a.onde_texto = texto;
}

/// Peneira e confere uma lista (os `config.json` em paralelo, 8 de cada vez).
fn avaliar(itens: &[Value], token: Option<&str>, maquina: &Maquina, pasta_modelos: &Path) -> Vec<Achado> {
    let mut achados: Vec<(Achado, bool)> = itens.iter().map(|v| peneirar(v, pasta_modelos)).collect();
    for bloco in achados.chunks_mut(8) {
        std::thread::scope(|s| {
            for (a, falta) in bloco.iter_mut() {
                if *falta {
                    s.spawn(move || conferir(a, token, maquina));
                }
            }
        });
    }
    achados.into_iter().map(|(a, _)| a).collect()
}

/// Um repositório pelo nome (`dono/nome`), conferido.
pub fn detalhar(repo: &str, token: Option<&str>, maquina: &Maquina, pasta_modelos: &Path) -> Result<Achado, String> {
    if !repositorio_valido(repo) {
        return Err(format!("\"{repo}\" não é um nome de repositório (dono/nome)"));
    }
    ficha(repo, token).map(|v| avaliar(&[v], token, maquina, pasta_modelos).remove(0))
}

/// A busca das outras funções: o que o Hugging Face acha por nome, sem conferir (quem confere é `cadastro::leitura`, ao escolher).
pub fn buscar_de(funcao: &str, texto: &str, token: Option<&str>) -> Result<Vec<Value>, String> {
    let itens = if let Some(repo) = como_repositorio(texto) {
        vec![ficha(&repo, token)?]
    } else {
        // cada família se publica com uma etiqueta: a busca já começa perto
        let (filtro, sem_texto) = match funcao {
            "transcricao" => ("", "whisper ggml"),
            "imagem" => ("&filter=text-to-image", ""),
            "voz" => ("", "VoxCPM2 gguf"),
            "musica" => ("", "ACE-Step gguf"),
            "efeito" => ("", "MOSS SoundEffect gguf"),
            "3d" => ("&filter=image-to-3d", ""),
            _ => return Err(format!("não há busca para \"{funcao}\"")),
        };
        let q = if texto.trim().is_empty() { sem_texto } else { texto.trim() };
        let busca = if q.is_empty() { String::new() } else { format!("&search={}", codificar(q)) };
        match json(&format!("{SITE}/api/models?sort=downloads&direction=-1&limit={MAX_RESULTADOS}{filtro}{busca}&{CAMPOS}"), token)? {
            (200, Value::Array(a)) => a,
            (s, _) => return Err(format!("o Hugging Face respondeu {s} à busca")),
        }
    };
    let etiqueta = |v: &Value, p: &str| v["tags"].as_array().into_iter().flatten().filter_map(Value::as_str).find_map(|t| t.strip_prefix(p).map(String::from)).unwrap_or_default();
    Ok(itens
        .iter()
        .map(|v| {
            serde_json::json!({
                "repositorio": v["id"], "downloads": v["downloads"], "curtidas": v["likes"], "atualizado": v["lastModified"],
                "licenca": etiqueta(v, "license:"), "restrito": v["gated"].as_str().is_some() || v["gated"].as_bool() == Some(true),
            })
        })
        .collect())
}

/// A busca. Um `dono/nome` (ou o endereço da página) vai direto ao repositório. Com `so_compativeis`, procura
/// dentro de cada arquitetura suportada (pegando também os ajustes finos da comunidade) e esconde os que não
/// rodam; sem, é a busca geral do site, com o motivo de cada um não rodar.
pub fn buscar(texto: &str, so_compativeis: bool, token: Option<&str>, maquina: &Maquina, pasta_modelos: &Path) -> Result<Vec<Achado>, String> {
    if let Some(repo) = como_repositorio(texto) {
        return detalhar(&repo, token, maquina, pasta_modelos).map(|a| vec![a]);
    }
    let busca = if texto.trim().is_empty() { String::new() } else { format!("&search={}", codificar(texto.trim())) };
    let mut itens: Vec<Value> = Vec::new();
    let consultas: Vec<String> = if so_compativeis {
        motor::arquiteturas::SUPORTADAS
            .iter()
            .map(|a| format!("{SITE}/api/models?filter={a}&filter=safetensors&sort=downloads&direction=-1&limit=30{busca}&{CAMPOS}"))
            .collect()
    } else {
        vec![format!("{SITE}/api/models?sort=downloads&direction=-1&limit={MAX_RESULTADOS}{busca}&{CAMPOS}")]
    };
    let respostas: Vec<Result<(u16, Value), String>> =
        std::thread::scope(|s| consultas.iter().map(|u| s.spawn(move || json(u, token))).collect::<Vec<_>>().into_iter().map(|h| h.join().unwrap()).collect());
    for r in respostas {
        match r? {
            (200, Value::Array(a)) => {
                for v in a {
                    if !itens.iter().any(|x| x["id"] == v["id"]) {
                        itens.push(v);
                    }
                }
            }
            (s, _) => return Err(format!("o Hugging Face respondeu {s} à busca")),
        }
    }
    itens.sort_by_key(|v| std::cmp::Reverse(v["downloads"].as_u64().unwrap_or(0)));
    let mut achados = avaliar(&itens, token, maquina, pasta_modelos);
    if so_compativeis {
        achados.retain(|a| a.veredito != Veredito::NaoRoda);
    }
    achados.truncate(MAX_RESULTADOS);
    Ok(achados)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn nomes_de_repositorio() {
        assert!(repositorio_valido("Qwen/Qwen3.5-4B"));
        assert!(repositorio_valido("google/gemma-4-E4B-it"));
        for ruim in ["", "Qwen", "a/b/c", "../x", "x/..", "x/.oculto", "x/-a", "x/a b", "x/a\\b", "x/a..b"] {
            assert!(!repositorio_valido(ruim), "{ruim}");
        }
        assert_eq!(como_repositorio(" Qwen/Qwen3.5-4B ").as_deref(), Some("Qwen/Qwen3.5-4B"));
        assert_eq!(como_repositorio("https://huggingface.co/Qwen/Qwen3.5-4B").as_deref(), Some("Qwen/Qwen3.5-4B"));
        assert_eq!(como_repositorio("https://huggingface.co/Qwen/Qwen3.5-4B/tree/main").as_deref(), Some("Qwen/Qwen3.5-4B"));
        assert_eq!(como_repositorio("qwen 4b"), None);
        assert_eq!(como_repositorio("gemma"), None);
        assert_eq!(codificar("qwen 4b/ç"), "qwen%204b%2F%C3%A7");
    }

    #[test]
    fn onde_cabe_por_tamanho() {
        let m = Maquina {
            ram_total: 48_000_000_000,
            placas: vec![("gpu:0".into(), "RTX 3080 Ti".into(), 12_884_901_888), ("gpu:1".into(), "GTX 1660 SUPER".into(), 6_442_450_944)],
            preferido: "gpu:0".into(),
        };
        assert_eq!(onde_cabe(memoria_q8(2_270_000_000), &m).0, "gpu:0");
        assert_eq!(onde_cabe(memoria_q8(9_650_000_000), &m).0, "gpu:0");
        assert_eq!(onde_cabe(memoria_q8(27_780_000_000), &m).0, "cpu");
        assert_eq!(onde_cabe(memoria_q8(125_000_000_000), &m).0, "");
        // a placa preferida primeiro; a outra se a preferida não comporta... e cabe nela
        let m2 = Maquina { preferido: "gpu:1".into(), ..m.clone() };
        assert_eq!(onde_cabe(memoria_q8(2_270_000_000), &m2).0, "gpu:1");
        assert_eq!(onde_cabe(memoria_q8(9_650_000_000), &m2).0, "gpu:0");
    }

    fn item(id: &str, model_type: &str, arquivos: &[&str]) -> Value {
        serde_json::json!({
            "id": id, "sha": "abc", "downloads": 10, "likes": 1, "gated": false, "tags": ["license:apache-2.0"],
            "config": { "model_type": model_type },
            "safetensors": { "parameters": { "BF16": 1_000_000_000u64 }, "total": 1_000_000_000u64, "totalFileSize": 2_000_000_000u64 },
            "siblings": arquivos.iter().map(|f| serde_json::json!({ "rfilename": f })).collect::<Vec<_>>(),
        })
    }

    #[test]
    fn peneira() {
        let pasta = std::env::temp_dir().join("motor-llm-teste-peneira-inexistente");
        let bom = ["config.json", "tokenizer.json", "model.safetensors"];
        let (a, falta) = peneirar(&item("x/bom", "qwen3_5", &bom), &pasta);
        assert!(falta, "{}", a.motivo);
        assert_eq!((a.licenca.as_str(), a.bytes_download, a.pasta.as_str()), ("apache-2.0", 2_000_000_000, "bom"));

        for (v, motivo) in [
            (item("x/a", "phi3", &bom), "arquitetura 'phi3' não suportada"),
            (item("x/b", "qwen3_5", &["config.json", "x.Q4_K_M.gguf"]), "GGUF"),
            (item("x/c", "qwen3_5", &["config.json", "model.safetensors"]), "tokenizer.json"),
            (item("x/d", "", &bom), "model_type"),
            (item("x/e", "qwen3_5", &["model.safetensors", "tokenizer.json"]), "config.json"),
        ] {
            let (a, falta) = peneirar(&v, &pasta);
            assert!(!falta && a.motivo.contains(motivo), "{}: '{}' sem '{motivo}'", a.repositorio, a.motivo);
        }
        let mut fp8 = item("x/f", "qwen3_5", &bom);
        fp8["config"]["quantization_config"] = serde_json::json!({ "quant_method": "fp8" });
        assert!(peneirar(&fp8, &pasta).0.motivo.contains("fp8"));
        let mut f16 = item("x/g", "qwen3_5", &bom);
        f16["safetensors"]["parameters"] = serde_json::json!({ "F16": 1_000_000_000u64 });
        assert!(peneirar(&f16, &pasta).0.motivo.contains("F16"));
    }
}
