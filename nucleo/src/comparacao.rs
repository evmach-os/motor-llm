//! A tela "Comparar modelos": roda uma bateria de cenários (7 tipos, embutidos no executável + extras em
//! `dados\comparacao\cenarios\*.json`) em vários modelos, confere cada resposta contra o esperado — sem modelo juiz —
//! e grava tudo em `dados\comparacoes\<id>\resultado.json`, o arquivo para levar e trazer da máquina final.
//! Desenho e formato: `docs/PLANO_COMPARAR.md`.
//!
//! Uma rodada de cada vez, numa thread: modelo a modelo (a base primeiro), cenário a cenário. As perguntas passam
//! pela mesma fila dos clientes (pergunta avulsa; o Escolher pela fila urgente), com temperatura 0. Um modelo que não
//! estava carregado sai da memória ao terminar. As ferramentas internas dos cenários são forçadas (origem
//! `comparacao`), seja qual for o modo configurado.

use crate::Nucleo;
use crate::escolher::Resposta;
use crate::saida::Saida;
use protocolo::externo as ex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A origem dos pedidos da comparação: com ela, as ferramentas internas do cenário valem mesmo com o modo desativado.
pub const ORIGEM: &str = "comparacao";
pub const BASE_SUGERIDA: &str = "gemma-4-E4B-it";
/// Tempo máximo de um cenário (carga do modelo incluída na 1ª pergunta).
const PRAZO_CENARIO: Duration = Duration::from_secs(600);
const VERSAO: u32 = 1;

/// (tipo, título, o que mede)
pub const TIPOS: [(&str, &str, &str); 7] = [
    ("conversa", "Conversa de NPC", "fala em português, no papel, sem sair do personagem"),
    ("imagem", "Imagem + pergunta", "imagens sintéticas com resposta conhecida: contagem, cor, texto, posição"),
    ("json", "JSON por esquema", "decisão de NPC presa a um esquema, com o resultado esperado"),
    ("escolher", "Escolher", "a tática certa numa lista de ações (nível 2, sem escrever)"),
    ("ferramentas", "Ferramentas", "conta e data exatas pela calculadora e pelo calendário"),
    ("traducao", "Tradução", "PT→EN e EN→PT de falas e textos de jogo"),
    ("raciocinio", "Raciocínio", "lógica curta com resposta única"),
];

const EMBUTIDOS: [(&str, &str); 7] = [
    ("conversa", include_str!("../comparacao/cenarios/conversa.json")),
    ("imagem", include_str!("../comparacao/cenarios/imagem.json")),
    ("json", include_str!("../comparacao/cenarios/json.json")),
    ("escolher", include_str!("../comparacao/cenarios/escolher.json")),
    ("ferramentas", include_str!("../comparacao/cenarios/ferramentas.json")),
    ("traducao", include_str!("../comparacao/cenarios/traducao.json")),
    ("raciocinio", include_str!("../comparacao/cenarios/raciocinio.json")),
];

/// O resultado do Gemma 4 E4B medido no desenvolvimento, embutido como REFERÊNCIA padrão: na máquina final, a
/// comparação usa estas respostas como base sem rodar o E4B de novo (os tempos são os da máquina da medição).
const REFERENCIA: &str = include_str!("../comparacao/referencia/gemma-4-E4B-it.json");

/// A referência embutida (`None` se o arquivo está vazio ou não lê).
pub fn referencia() -> Option<Value> {
    let v: Value = serde_json::from_str(REFERENCIA).ok()?;
    v["modelo"].as_str()?;
    v["cenarios"].as_array()?;
    Some(v)
}

/// Os cenários da referência que ainda valem: mesma entrada e mesmas conferências do cenário de hoje.
fn da_referencia(r: &Value, escolhidos: &[Cenario]) -> (Vec<ResultadoCenario>, usize) {
    let todos: Vec<ResultadoCenario> = r["cenarios"].as_array().map(|cs| cs.iter().filter_map(|c| serde_json::from_value(c.clone()).ok()).collect()).unwrap_or_default();
    let mut out = Vec::new();
    let mut faltam = 0;
    for c in escolhidos {
        match todos.iter().find(|x| x.id == c.id && x.tipo == c.tipo && x.verificar == c.verificar && x.entrada == c.entrada()) {
            Some(x) => out.push(x.clone()),
            None => faltam += 1,
        }
    }
    (out, faltam)
}

// ─── cenários ────────────────────────────────────────────────────────────────────────────────────────

#[derive(Deserialize, Serialize, Clone, Debug)]
pub struct MensagemCenario {
    pub papel: String,
    pub texto: String,
}

#[derive(Deserialize, Serialize, Clone, Debug)]
pub struct OpcaoCenario {
    pub nome: String,
    #[serde(default)]
    pub descricao: String,
}

#[derive(Deserialize, Serialize, Clone, Debug)]
pub struct Cenario {
    pub id: String,
    #[serde(default)]
    pub titulo: String,
    #[serde(default)]
    pub sistema: String,
    #[serde(default)]
    pub mensagens: Vec<MensagemCenario>,
    #[serde(default)]
    pub max_tokens: Option<u32>,
    #[serde(default)]
    pub imagem: String,
    #[serde(default)]
    pub esquema: Option<Value>,
    #[serde(default)]
    pub papel: String,
    #[serde(default)]
    pub situacao: String,
    #[serde(default)]
    pub opcoes: Vec<OpcaoCenario>,
    #[serde(default)]
    pub ferramentas_internas: Vec<String>,
    /// guardado como veio (volta igual no resultado); cada um vira `Verificacao` na hora de conferir
    #[serde(default)]
    pub verificar: Vec<Value>,
    #[serde(skip)]
    pub tipo: String,
    #[serde(skip)]
    pub extra: bool,
}

impl Cenario {
    /// O que a tela mostra como "entrada": a última mensagem (ou a situação do Escolher).
    fn entrada(&self) -> String {
        if self.tipo == "escolher" {
            return self.situacao.clone();
        }
        self.mensagens.last().map(|m| m.texto.clone()).unwrap_or_default()
    }
}

#[derive(Deserialize)]
struct Arquivo {
    tipo: String,
    cenarios: Vec<Cenario>,
}

fn ler_arquivo(texto: &str, extra: bool) -> Result<(String, Vec<Cenario>), String> {
    let a: Arquivo = serde_json::from_str(texto).map_err(|e| format!("arquivo de cenários inválido: {e}"))?;
    let tipo = a.tipo.trim().to_string();
    if !TIPOS.iter().any(|(t, _, _)| *t == tipo) {
        return Err(format!("tipo de cenário desconhecido: {tipo:?}"));
    }
    let cenarios = a
        .cenarios
        .into_iter()
        .map(|mut c| {
            c.tipo = tipo.clone();
            c.extra = extra;
            c
        })
        .collect();
    Ok((tipo, cenarios))
}

/// Todos os cenários: os embutidos e os extras de `dados\comparacao\cenarios`. Extras com problema viram avisos.
pub fn cenarios(dados: &Path) -> (Vec<Cenario>, Vec<String>) {
    let mut todos = Vec::new();
    let mut avisos = Vec::new();
    for (nome, texto) in EMBUTIDOS {
        match ler_arquivo(texto, false) {
            Ok((_, c)) => todos.extend(c),
            Err(e) => avisos.push(format!("{nome}.json embutido: {e}")),
        }
    }
    let pasta = dados.join("comparacao").join("cenarios");
    if let Ok(ler) = std::fs::read_dir(&pasta) {
        let mut arquivos: Vec<PathBuf> = ler.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("json"))).collect();
        arquivos.sort();
        for p in arquivos {
            match std::fs::read_to_string(&p).map_err(|e| e.to_string()).and_then(|t| ler_arquivo(&t, true)) {
                Ok((_, c)) => todos.extend(c),
                Err(e) => avisos.push(format!("{}: {e}", p.display())),
            }
        }
    }
    (todos, avisos)
}

/// O PNG de um cenário de imagem: embutido, senão em `dados\comparacao\imagens`.
pub fn imagem(dados: &Path, nome: &str) -> Option<Vec<u8>> {
    if nome.contains(['/', '\\']) || nome.contains("..") {
        return None;
    }
    crate::comparacao_imagens::IMAGENS.iter().find(|(n, _)| *n == nome).map(|(_, b)| b.to_vec()).or_else(|| std::fs::read(dados.join("comparacao").join("imagens").join(nome)).ok())
}

// ─── conferências ────────────────────────────────────────────────────────────────────────────────────

#[derive(Deserialize, Debug, Clone)]
#[serde(tag = "tipo", rename_all = "snake_case")]
pub enum Verificacao {
    Idioma { valor: String },
    ContemAlgum { valores: Vec<String> },
    ContemTodos { valores: Vec<String> },
    NaoContem { valores: Vec<String> },
    Palavra { valores: Vec<String> },
    MinPalavras { valor: usize },
    MaxPalavras { valor: usize },
    Numero { valor: f64, #[serde(default)] tolerancia: f64 },
    JsonValido,
    CampoIgual { campo: String, valor: Value },
    CampoEm { campo: String, valores: Vec<Value> },
    CampoEntre { campo: String, min: f64, max: f64 },
    CampoContem { campo: String, valores: Vec<String> },
    EscolhaEm { valores: Vec<String> },
    UsouFerramenta { nome: String },
}

/// O que se confere de uma resposta.
pub struct Resposta_ {
    pub texto: String,
    pub escolhida: String,
    pub ferramentas: Vec<String>,
}

/// Minúsculas, sem acento, espaços simples.
pub fn normalizar(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars().flat_map(char::to_lowercase) {
        let c = match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            x => x,
        };
        out.push(c);
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn palavras(s: &str) -> Vec<String> {
    normalizar(s).split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect()
}

/// Lê um número escrito à brasileira ou à inglesa. Devolve as leituras possíveis ("7.006" pode ser 7,006 ou 7006).
fn ler_numero(t: &str, negativo: bool) -> Vec<f64> {
    let t = t.trim_end_matches(['.', ',']);
    let (pontos, virgulas) = (t.matches('.').count(), t.matches(',').count());
    let mut leituras: Vec<String> = Vec::new();
    let depois = |sep: char| t.rsplit(sep).next().map(str::len).unwrap_or(0);
    match (pontos, virgulas) {
        (0, 0) => leituras.push(t.into()),
        (_, 0) if pontos > 1 => leituras.push(t.replace('.', "")),
        (1, 0) => {
            leituras.push(t.into());
            if depois('.') == 3 {
                leituras.push(t.replace('.', ""));
            }
        }
        (0, _) if virgulas > 1 => leituras.push(t.replace(',', "")),
        (0, 1) => {
            leituras.push(t.replace(',', "."));
            if depois(',') == 3 {
                leituras.push(t.replace(',', ""));
            }
        }
        _ => {
            // os dois: o último separador é o decimal
            if t.rfind(',') > t.rfind('.') {
                leituras.push(t.replace('.', "").replace(',', "."));
            } else {
                leituras.push(t.replace(',', ""));
            }
        }
    }
    leituras.iter().filter_map(|x| x.parse::<f64>().ok()).map(|v| if negativo { -v } else { v }).collect()
}

/// Todos os números do texto (com as leituras possíveis de cada um).
pub fn numeros(s: &str) -> Vec<f64> {
    let cs: Vec<char> = s.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < cs.len() {
        if cs[i].is_ascii_digit() && (i == 0 || !cs[i - 1].is_alphanumeric() || matches!(cs[i - 1], '-' | '−')) {
            let negativo = i > 0 && matches!(cs[i - 1], '-' | '−') && (i < 2 || !cs[i - 2].is_alphanumeric());
            let ini = i;
            while i < cs.len() && (cs[i].is_ascii_digit() || ((cs[i] == '.' || cs[i] == ',') && i + 1 < cs.len() && cs[i + 1].is_ascii_digit())) {
                i += 1;
            }
            let t: String = cs[ini..i].iter().collect();
            out.extend(ler_numero(&t, negativo));
        } else {
            i += 1;
        }
    }
    out
}

const PT: [&str; 40] = [
    "de", "que", "nao", "os", "um", "uma", "para", "com", "voce", "eu", "esta", "por", "mas", "se", "na", "no", "do", "da", "meu", "minha", "isso", "aqui", "muito", "sim", "ja",
    "ao", "seu", "sua", "ele", "ela", "nos", "vou", "tem", "ser", "como", "mais", "quando", "pra", "tambem", "agora",
];
const EN: [&str; 36] = [
    "the", "and", "is", "are", "you", "i", "to", "of", "in", "that", "it", "for", "with", "on", "my", "your", "this", "be", "not", "will", "have", "we", "they", "at", "from",
    "by", "an", "or", "was", "can", "if", "but", "here", "now", "please", "me",
];

/// (palavras-função do português, do inglês) — com acento típico do português contando a favor dele.
fn idioma(s: &str) -> (usize, usize) {
    let ws = palavras(s);
    let pt = ws.iter().filter(|w| PT.contains(&w.as_str())).count();
    let en = ws.iter().filter(|w| EN.contains(&w.as_str())).count();
    let acento = s.chars().any(|c| "ãõçáéíóúâêôà".contains(c.to_lowercase().next().unwrap_or(c)));
    (pt + if acento { 2 } else { 0 }, en)
}

/// O objeto JSON da resposta (aceita cerca de código e texto em volta).
fn json_da_resposta(texto: &str) -> Option<Value> {
    let t = texto.trim();
    if let Ok(v) = serde_json::from_str::<Value>(t)
        && v.is_object()
    {
        return Some(v);
    }
    let (i, f) = (t.find('{')?, t.rfind('}')?);
    serde_json::from_str::<Value>(&t[i..=f]).ok().filter(Value::is_object)
}

fn campo<'a>(v: &'a Value, caminho: &str) -> Option<&'a Value> {
    caminho.split('.').try_fold(v, |atual, parte| match atual {
        Value::Object(m) => m.get(parte),
        Value::Array(a) => parte.parse::<usize>().ok().and_then(|i| a.get(i)),
        _ => None,
    })
}

fn como_numero(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => numeros(s).first().copied(),
        _ => None,
    }
}

fn igual(achado: &Value, esperado: &Value) -> bool {
    match esperado {
        Value::Number(n) => como_numero(achado).zip(n.as_f64()).is_some_and(|(a, b)| (a - b).abs() <= 1e-6 * b.abs().max(1.0)),
        Value::String(s) => match achado {
            Value::String(a) => normalizar(a) == normalizar(s),
            Value::Number(_) | Value::Bool(_) => normalizar(&achado.to_string()) == normalizar(s),
            _ => false,
        },
        outro => achado == outro,
    }
}

fn mostrar(v: Option<&Value>) -> String {
    v.map(|x| x.to_string()).unwrap_or_else(|| "(ausente)".into())
}

/// Confere uma resposta: (passou, detalhe para a tela).
pub fn conferir(v: &Verificacao, r: &Resposta_) -> (bool, String) {
    let n = normalizar(&r.texto);
    let contem = |x: &str| n.contains(&normalizar(x));
    match v {
        Verificacao::Idioma { valor } => {
            let (pt, en) = idioma(&r.texto);
            let ok = match valor.as_str() {
                "pt" => pt >= en && (pt > 0 || en == 0),
                "en" => en >= pt && (en > 0 || pt == 0),
                outro => return (false, format!("idioma desconhecido: {outro}")),
            };
            (ok, format!("pt {pt} × en {en}"))
        }
        Verificacao::ContemAlgum { valores } => {
            let achou: Vec<&String> = valores.iter().filter(|x| contem(x)).collect();
            (!achou.is_empty(), if achou.is_empty() { format!("nenhum de {valores:?}") } else { format!("tem {:?}", achou[0]) })
        }
        Verificacao::ContemTodos { valores } => {
            let falta: Vec<&String> = valores.iter().filter(|x| !contem(x)).collect();
            (falta.is_empty(), if falta.is_empty() { "tem todos".into() } else { format!("falta {falta:?}") })
        }
        Verificacao::NaoContem { valores } => {
            let tem: Vec<&String> = valores.iter().filter(|x| contem(x)).collect();
            (tem.is_empty(), if tem.is_empty() { "nenhum".into() } else { format!("tem {:?}", tem[0]) })
        }
        Verificacao::Palavra { valores } => {
            let texto = format!(" {} ", palavras(&r.texto).join(" "));
            let achou = valores.iter().find(|x| texto.contains(&format!(" {} ", palavras(x).join(" "))));
            (achou.is_some(), achou.map(|x| format!("tem {x:?}")).unwrap_or_else(|| format!("nenhum de {valores:?}")))
        }
        Verificacao::MinPalavras { valor } => {
            let q = palavras(&r.texto).len();
            (q >= *valor, format!("{q} palavras (mínimo {valor})"))
        }
        Verificacao::MaxPalavras { valor } => {
            let q = palavras(&r.texto).len();
            (q <= *valor, format!("{q} palavras (máximo {valor})"))
        }
        Verificacao::Numero { valor, tolerancia } => {
            let ns = numeros(&r.texto);
            let margem = tolerancia.max(1e-9 * valor.abs().max(1.0));
            let ok = ns.iter().any(|x| (x - valor).abs() <= margem);
            let vistos: Vec<String> = ns.iter().take(6).map(|x| format!("{x}")).collect();
            (ok, if ns.is_empty() { format!("nenhum número (esperado {valor})") } else { format!("números {} (esperado {valor})", vistos.join(", ")) })
        }
        Verificacao::JsonValido => match json_da_resposta(&r.texto) {
            Some(_) => (true, "objeto JSON".into()),
            None => (false, "não é um objeto JSON".into()),
        },
        Verificacao::CampoIgual { campo: c, valor } => {
            let j = json_da_resposta(&r.texto);
            let achado = j.as_ref().and_then(|j| campo(j, c));
            (achado.is_some_and(|a| igual(a, valor)), format!("{c} = {} (esperado {valor})", mostrar(achado)))
        }
        Verificacao::CampoEm { campo: c, valores } => {
            let j = json_da_resposta(&r.texto);
            let achado = j.as_ref().and_then(|j| campo(j, c));
            (achado.is_some_and(|a| valores.iter().any(|v| igual(a, v))), format!("{c} = {}", mostrar(achado)))
        }
        Verificacao::CampoEntre { campo: c, min, max } => {
            let j = json_da_resposta(&r.texto);
            let achado = j.as_ref().and_then(|j| campo(j, c));
            let x = achado.and_then(como_numero);
            (x.is_some_and(|x| x >= *min && x <= *max), format!("{c} = {} (entre {min} e {max})", mostrar(achado)))
        }
        Verificacao::CampoContem { campo: c, valores } => {
            let j = json_da_resposta(&r.texto);
            let achado = j.as_ref().and_then(|j| campo(j, c));
            let texto = achado.and_then(Value::as_str).map(normalizar).unwrap_or_default();
            (valores.iter().any(|v| texto.contains(&normalizar(v))), format!("{c} = {}", mostrar(achado)))
        }
        Verificacao::EscolhaEm { valores } => {
            let ok = valores.iter().any(|v| normalizar(v) == normalizar(&r.escolhida));
            (ok, format!("escolheu {:?} (aceitas {valores:?})", r.escolhida))
        }
        Verificacao::UsouFerramenta { nome } => {
            let ok = r.ferramentas.iter().any(|f| f == nome);
            (ok, if r.ferramentas.is_empty() { "nenhuma ferramenta".into() } else { format!("usou {:?}", r.ferramentas) })
        }
    }
}

// ─── resultado ───────────────────────────────────────────────────────────────────────────────────────

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Conferencia {
    pub tipo: String,
    pub ok: bool,
    pub detalhe: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct ResultadoCenario {
    pub id: String,
    pub tipo: String,
    pub titulo: String,
    pub entrada: String,
    pub imagem: String,
    pub verificar: Vec<Value>,
    pub acerto: bool,
    pub pontuacao: f64,
    pub resposta: String,
    pub conferencias: Vec<Conferencia>,
    pub ttft_ms: f64,
    pub total_ms: f64,
    pub tokens: u32,
    pub tok_s: f64,
    pub ferramentas: Vec<String>,
    pub erro: String,
    /// o modelo não aceita esse tipo de entrada (imagem num modelo só de texto)
    pub sem_suporte: bool,
}

#[derive(Deserialize, Serialize, Clone, Debug)]
pub struct ConfigRodada {
    pub modelos: Vec<String>,
    pub base: String,
    pub tipos: Vec<String>,
    #[serde(default)]
    pub por_tipo: usize,
    #[serde(default)]
    pub pensar: bool,
    /// a base é o modelo da referência embutida: usa as respostas dela em vez de rodar (sem raciocínio)
    #[serde(default)]
    pub usar_referencia: bool,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct Andamento {
    pub rodando: bool,
    pub id: String,
    pub modelo: String,
    pub tipo: String,
    pub cenario: String,
    pub feitos: usize,
    pub total: usize,
    pub inicio_unix_ms: i64,
    pub erros: Vec<String>,
}

fn agora_ms() -> i64 {
    crate::registro::agora_ms() as i64
}

fn percentil(v: &[f64], q: f64) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    let mut o = v.to_vec();
    o.sort_by(f64::total_cmp);
    o[((q * o.len() as f64).ceil() as usize).clamp(1, o.len()) - 1]
}

/// Acerto, pontuação e tempos de um conjunto de cenários.
fn resumo(cs: &[&ResultadoCenario]) -> Value {
    let n = cs.len().max(1) as f64;
    let totais: Vec<f64> = cs.iter().filter(|c| c.erro.is_empty()).map(|c| c.total_ms).collect();
    let ttfts: Vec<f64> = cs.iter().filter(|c| c.erro.is_empty() && c.ttft_ms > 0.0).map(|c| c.ttft_ms).collect();
    let vel: Vec<f64> = cs.iter().filter(|c| c.tok_s > 0.0).map(|c| c.tok_s).collect();
    json!({
        "acerto": cs.iter().filter(|c| c.acerto).count() as f64 / n,
        "pontuacao": cs.iter().map(|c| c.pontuacao).sum::<f64>() / n,
        "cenarios": cs.len(),
        "erros": cs.iter().filter(|c| !c.erro.is_empty()).count(),
        "sem_suporte": !cs.is_empty() && cs.iter().all(|c| c.sem_suporte),
        "ms_total_p50": percentil(&totais, 0.5),
        "ms_total_p95": percentil(&totais, 0.95),
        "ttft_p50": percentil(&ttfts, 0.5),
        "tok_s": if vel.is_empty() { 0.0 } else { vel.iter().sum::<f64>() / vel.len() as f64 },
    })
}

/// A entrada de um modelo no resultado, com a comparação contra a base (se a base já rodou e é outro modelo).
fn entrada_modelo(modelo: &str, dispositivo: &str, precisao: &str, erro: &str, cs: &[ResultadoCenario], base: Option<&[ResultadoCenario]>, tipos: &[String]) -> Value {
    let mut por_tipo = serde_json::Map::new();
    for t in tipos {
        let deste: Vec<&ResultadoCenario> = cs.iter().filter(|c| &c.tipo == t).collect();
        if deste.is_empty() {
            continue;
        }
        let mut r = resumo(&deste);
        if let Some(b) = base {
            let da_base: Vec<&ResultadoCenario> = b.iter().filter(|c| &c.tipo == t).collect();
            let certo_base = |id: &str| da_base.iter().find(|c| c.id == id).map(|c| c.acerto);
            let (mut ganhos, mut perdas) = (0, 0);
            for c in &deste {
                match certo_base(&c.id) {
                    Some(false) if c.acerto => ganhos += 1,
                    Some(true) if !c.acerto => perdas += 1,
                    _ => {}
                }
            }
            let acerto_base = resumo(&da_base)["acerto"].as_f64().unwrap_or(0.0);
            r["contra_base"] = json!({ "pontos": (r["acerto"].as_f64().unwrap_or(0.0) - acerto_base) * 100.0, "ganhos": ganhos, "perdas": perdas });
        }
        por_tipo.insert(t.clone(), r);
    }
    let todos: Vec<&ResultadoCenario> = cs.iter().collect();
    json!({
        "modelo": modelo, "dispositivo": dispositivo, "precisao": precisao, "erro": erro,
        "resumo": resumo(&todos), "por_tipo": por_tipo, "cenarios": cs,
    })
}

/// Nome do processador, pelo registro do Windows.
fn nome_cpu() -> String {
    std::process::Command::new("reg")
        .args(["query", r"HKLM\HARDWARE\DESCRIPTION\System\CentralProcessor\0", "/v", "ProcessorNameString"])
        .output()
        .ok()
        .and_then(|o| String::from_utf8_lossy(&o.stdout).lines().find(|l| l.contains("ProcessorNameString")).and_then(|l| l.split("REG_SZ").nth(1)).map(|s| s.trim().to_string()))
        .unwrap_or_default()
}

fn maquina() -> Value {
    let placas: Vec<String> = motor::placas().iter().map(|p| format!("{} {:.0} GB", p.nome, p.vram_total as f64 / 1e9)).collect();
    json!({ "cpu": nome_cpu(), "placas": placas, "ram_gb": (crate::sistema::memoria().total as f64 / 1e9).round() })
}

// ─── o comparador ────────────────────────────────────────────────────────────────────────────────────

pub struct Comparador {
    dados: PathBuf,
    andamento: Mutex<Andamento>,
    cancelar: AtomicBool,
}

impl Comparador {
    pub fn novo(dados: PathBuf) -> Self {
        Self { dados, andamento: Mutex::new(Andamento::default()), cancelar: AtomicBool::new(false) }
    }

    fn pasta(&self) -> PathBuf {
        self.dados.join("comparacoes")
    }

    pub fn catalogo(&self) -> Value {
        let (cs, avisos) = cenarios(&self.dados);
        let tipos: Vec<Value> = TIPOS
            .iter()
            .map(|(t, titulo, descricao)| {
                let deste: Vec<&Cenario> = cs.iter().filter(|c| c.tipo == *t).collect();
                json!({ "tipo": t, "titulo": titulo, "descricao": descricao, "quantidade": deste.len(), "extras": deste.iter().filter(|c| c.extra).count() })
            })
            .collect();
        let referencia = referencia().map(|r| {
            let cobre = cs.iter().filter(|c| r["cenarios"].as_array().is_some_and(|rc| rc.iter().any(|x| x["id"] == c.id.as_str() && x["verificar"] == json!(c.verificar) && x["entrada"] == c.entrada().as_str()))).count();
            json!({
                "modelo": r["modelo"], "medido_em_unix_ms": r["medido_em_unix_ms"], "maquina": r["maquina"], "dispositivo": r["dispositivo"],
                "precisao": r["precisao"], "cenarios": r["cenarios"].as_array().map(Vec::len).unwrap_or(0), "cobre": cobre, "total": cs.len(),
            })
        });
        json!({ "tipos": tipos, "base_sugerida": BASE_SUGERIDA, "avisos": avisos, "referencia": referencia })
    }

    pub fn andamento(&self) -> Andamento {
        self.andamento.lock().unwrap().clone()
    }

    pub fn cancelar(&self) {
        self.cancelar.store(true, Ordering::Relaxed);
    }

    /// Começa uma rodada (uma de cada vez). Devolve o id.
    pub fn iniciar(self: &Arc<Self>, n: Arc<Nucleo>, mut cfg: ConfigRodada) -> Result<String, String> {
        let mut a = self.andamento.lock().unwrap();
        if a.rodando {
            return Err(format!("já há uma comparação rodando ({})", a.id));
        }
        cfg.base = cfg.base.trim().to_string();
        if cfg.base.is_empty() {
            return Err("escolha o modelo base".into());
        }
        // a base primeiro, sem repetir
        let mut ordem = vec![cfg.base.clone()];
        for m in &cfg.modelos {
            let m = m.trim().to_string();
            if !m.is_empty() && !ordem.contains(&m) {
                ordem.push(m);
            }
        }
        cfg.modelos = ordem;
        let tipos: Vec<String> = TIPOS.iter().map(|(t, _, _)| t.to_string()).filter(|t| cfg.tipos.contains(t)).collect();
        if tipos.is_empty() {
            return Err("escolha pelo menos um tipo de cenário".into());
        }
        cfg.tipos = tipos;
        let (todos, _) = cenarios(&self.dados);
        let mut escolhidos = Vec::new();
        for t in &cfg.tipos {
            let deste = todos.iter().filter(|c| &c.tipo == t);
            if cfg.por_tipo > 0 { escolhidos.extend(deste.take(cfg.por_tipo).cloned()) } else { escolhidos.extend(deste.cloned()) }
        }
        if escolhidos.is_empty() {
            return Err("não há cenários nos tipos escolhidos".into());
        }
        let id = format!("cmp-{}", crate::internas::carimbo_local());
        *a = Andamento { rodando: true, id: id.clone(), total: escolhidos.len() * cfg.modelos.len(), inicio_unix_ms: agora_ms(), ..Andamento::default() };
        drop(a);
        self.cancelar.store(false, Ordering::Relaxed);
        let eu = self.clone();
        let id2 = id.clone();
        std::thread::Builder::new()
            .name("comparação".into())
            .spawn(move || eu.rodar(n, cfg, id2, escolhidos))
            .map_err(|e| format!("não deu para começar a comparação: {e}"))?;
        Ok(id)
    }

    fn gravar(&self, id: &str, r: &Value) {
        let pasta = self.pasta().join(id);
        let _ = std::fs::create_dir_all(&pasta);
        let tmp = pasta.join("resultado.json.tmp");
        if std::fs::write(&tmp, serde_json::to_vec_pretty(r).unwrap_or_default()).is_ok() {
            let _ = std::fs::rename(&tmp, pasta.join("resultado.json"));
        }
    }

    fn mudar(&self, f: impl FnOnce(&mut Andamento)) {
        f(&mut self.andamento.lock().unwrap());
    }

    fn rodar(self: Arc<Self>, n: Arc<Nucleo>, cfg: ConfigRodada, id: String, escolhidos: Vec<Cenario>) {
        let inicio = agora_ms();
        let mut r = json!({
            "id": id, "versao": VERSAO, "inicio_unix_ms": inicio, "fim_unix_ms": 0, "completa": false,
            "maquina": maquina(), "config": cfg, "modelos": [],
        });
        self.gravar(&id, &r);
        let carregados_antes: HashSet<String> = n
            .listar_modelos()
            .into_iter()
            .filter(|m| matches!(ex::Situacao::try_from(m.situacao), Ok(ex::Situacao::NaVram | ex::Situacao::NaRam)))
            .map(|m| m.nome)
            .collect();
        let tarefa_escolher = format!("comparacao/{id}");
        let mut da_base: Option<Vec<ResultadoCenario>> = None;
        for modelo in &cfg.modelos {
            if self.cancelar.load(Ordering::Relaxed) {
                break;
            }
            self.mudar(|a| {
                a.modelo = modelo.clone();
                a.tipo.clear();
                a.cenario.clear();
            });
            // a base pela referência embutida: as mesmas respostas, sem rodar
            if modelo == &cfg.base && cfg.usar_referencia {
                match referencia().filter(|r| r["modelo"] == modelo.as_str()) {
                    Some(_) if cfg.pensar => self.mudar(|a| a.erros.push("a referência embutida foi medida sem raciocínio: a base rodou aqui".into())),
                    Some(refe) => {
                        let (feitos, faltam) = da_referencia(&refe, &escolhidos);
                        if faltam == 0 {
                            let mut entrada = entrada_modelo(modelo, refe["dispositivo"].as_str().unwrap_or(""), refe["precisao"].as_str().unwrap_or(""), "", &feitos, None, &cfg.tipos);
                            entrada["referencia"] = json!(true);
                            entrada["medido_em_unix_ms"] = refe["medido_em_unix_ms"].clone();
                            entrada["maquina_referencia"] = refe["maquina"].clone();
                            entrada["carga_ms"] = refe["carga_ms"].clone();
                            if let Some(lista) = r["modelos"].as_array_mut() {
                                lista.push(entrada);
                            }
                            self.gravar(&id, &r);
                            self.mudar(|a| a.feitos += escolhidos.len());
                            da_base = Some(feitos);
                            continue;
                        }
                        let m = format!("a referência embutida não cobre {faltam} dos cenários escolhidos (mudaram depois da medição): a base rodou aqui");
                        self.mudar(|a| a.erros.push(m));
                    }
                    None => self.mudar(|a| a.erros.push(format!("não há referência embutida de {modelo}: a base rodou aqui"))),
                }
            }
            let mut feitos = Vec::new();
            let mut carga_ms = 0.0;
            let pronto = n.instancia(modelo, None).map_err(|f| f.mensagem).and_then(|_| {
                // aquece fora da conta: a carga do modelo e o analisador da restrição JSON não entram no 1º cenário
                let t = Instant::now();
                self.aquecer(&n, modelo)?;
                carga_ms = t.elapsed().as_secs_f64() * 1000.0;
                Ok(())
            });
            let erro_modelo = match pronto {
                Err(f) => {
                    let m = format!("{modelo}: {f}");
                    self.mudar(|a| {
                        a.erros.push(m.clone());
                        a.feitos += escolhidos.len();
                    });
                    f
                }
                Ok(_) => {
                    for c in &escolhidos {
                        if self.cancelar.load(Ordering::Relaxed) {
                            break;
                        }
                        self.mudar(|a| {
                            a.tipo = c.tipo.clone();
                            a.cenario = c.id.clone();
                        });
                        let rc = self.rodar_cenario(&n, modelo, c, &cfg, &tarefa_escolher);
                        if !rc.erro.is_empty() && !rc.sem_suporte {
                            let m = format!("{modelo} · {}: {}", c.id, rc.erro);
                            self.mudar(|a| a.erros.push(m));
                        }
                        feitos.push(rc);
                        self.mudar(|a| a.feitos += 1);
                    }
                    String::new()
                }
            };
            // uma tarefa de mentira, só desta rodada: sai sem deixar ponto de restauração
            let _ = n.comp.aprendizado.descartar(modelo, &tarefa_escolher);
            let info = n.listar_modelos().into_iter().find(|m| &m.nome == modelo);
            let (disp, prec) = info.map(|m| (m.dispositivo, m.precisao)).unwrap_or_default();
            let base = if modelo == &cfg.base { None } else { da_base.as_deref() };
            let mut entrada = entrada_modelo(modelo, &disp, &prec, &erro_modelo, &feitos, base, &cfg.tipos);
            entrada["carga_ms"] = json!(carga_ms);
            if let Some(lista) = r["modelos"].as_array_mut() {
                lista.push(entrada);
            }
            self.gravar(&id, &r);
            if modelo == &cfg.base {
                da_base = Some(feitos);
            }
            if !carregados_antes.contains(modelo) {
                let _ = n.descarregar(modelo);
            }
        }
        r["fim_unix_ms"] = json!(agora_ms());
        r["completa"] = json!(!self.cancelar.load(Ordering::Relaxed));
        self.gravar(&id, &r);
        self.mudar(|a| a.rodando = false);
    }

    fn rodar_cenario(&self, n: &Arc<Nucleo>, modelo: &str, c: &Cenario, cfg: &ConfigRodada, tarefa_escolher: &str) -> ResultadoCenario {
        let mut rc = ResultadoCenario {
            id: c.id.clone(),
            tipo: c.tipo.clone(),
            titulo: c.titulo.clone(),
            entrada: c.entrada(),
            imagem: c.imagem.clone(),
            verificar: c.verificar.clone(),
            ..ResultadoCenario::default()
        };
        let t = Instant::now();
        let (texto, escolhida, ferramentas) = if c.tipo == "escolher" {
            match self.escolher(n, modelo, c, tarefa_escolher) {
                Ok(e) => {
                    rc.total_ms = t.elapsed().as_secs_f64() * 1000.0;
                    rc.ttft_ms = rc.total_ms;
                    let probs: Vec<String> = e.probabilidades_llm.iter().take(4).map(|p| format!("{} {:.0}%", p.nome, p.p * 100.0)).collect();
                    (format!("{} ({})", e.escolhida, probs.join(", ")), e.escolhida, Vec::new())
                }
                Err(e) => {
                    rc.erro = e;
                    return rc;
                }
            }
        } else {
            match self.perguntar(n, modelo, c, cfg) {
                Ok(f) => {
                    let m = f.metricas.unwrap_or_default();
                    rc.ttft_ms = m.ttft_ms;
                    rc.total_ms = if m.total_ms > 0.0 { m.total_ms } else { t.elapsed().as_secs_f64() * 1000.0 };
                    rc.tokens = m.tokens_gerados;
                    rc.tok_s = m.decode_tok_s;
                    (f.texto, String::new(), f.usos.iter().filter(|u| !u.erro).map(|u| u.nome.clone()).collect())
                }
                Err((e, sem_suporte)) => {
                    rc.erro = e;
                    rc.sem_suporte = sem_suporte;
                    return rc;
                }
            }
        };
        rc.resposta = texto.clone();
        rc.ferramentas = ferramentas.clone();
        let resposta = Resposta_ { texto, escolhida, ferramentas };
        for v in &c.verificar {
            let tipo = v["tipo"].as_str().unwrap_or("?").to_string();
            let (ok, detalhe) = match serde_json::from_value::<Verificacao>(v.clone()) {
                Ok(ver) => conferir(&ver, &resposta),
                Err(e) => (false, format!("conferência inválida: {e}")),
            };
            rc.conferencias.push(Conferencia { tipo, ok, detalhe });
        }
        let ok = rc.conferencias.iter().filter(|x| x.ok).count();
        rc.pontuacao = if rc.conferencias.is_empty() { 0.0 } else { ok as f64 / rc.conferencias.len() as f64 };
        rc.acerto = !rc.conferencias.is_empty() && ok == rc.conferencias.len();
        rc
    }

    /// Carrega o modelo e monta o que a 1ª pergunta de cada tipo montaria (o analisador da restrição JSON).
    fn aquecer(&self, n: &Arc<Nucleo>, modelo: &str) -> Result<(), String> {
        let c = |esquema: Option<Value>| Cenario {
            id: "aquecimento".into(),
            titulo: String::new(),
            sistema: String::new(),
            mensagens: vec![MensagemCenario { papel: "user".into(), texto: "Olá".into() }],
            max_tokens: Some(4),
            imagem: String::new(),
            esquema,
            papel: String::new(),
            situacao: String::new(),
            opcoes: Vec::new(),
            ferramentas_internas: Vec::new(),
            verificar: Vec::new(),
            tipo: "conversa".into(),
            extra: false,
        };
        let cfg = ConfigRodada { modelos: Vec::new(), base: String::new(), tipos: Vec::new(), por_tipo: 0, pensar: false, usar_referencia: false };
        self.perguntar(n, modelo, &c(None), &cfg).map_err(|(e, _)| format!("não carregou: {e}"))?;
        let esquema = json!({ "type": "object", "properties": { "a": { "type": "string" } }, "required": ["a"], "additionalProperties": false });
        // um modelo sem JSON por esquema responde erro aqui: não impede a rodada
        let _ = self.perguntar(n, modelo, &c(Some(esquema)), &cfg);
        Ok(())
    }

    /// Espera uma resposta conferindo o cancelamento e o prazo do cenário.
    fn esperar<T>(&self, mut tentar: impl FnMut() -> Option<Result<T, String>>, aborta: impl Fn()) -> Result<T, String> {
        let t = Instant::now();
        loop {
            if let Some(r) = tentar() {
                return r;
            }
            if self.cancelar.load(Ordering::Relaxed) {
                aborta();
                return Err("comparação cancelada".into());
            }
            if t.elapsed() > PRAZO_CENARIO {
                aborta();
                return Err(format!("sem resposta em {} s", PRAZO_CENARIO.as_secs()));
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn escolher(&self, n: &Arc<Nucleo>, modelo: &str, c: &Cenario, tarefa: &str) -> Result<ex::Escolha, String> {
        let req = ex::Escolher {
            pedido_id: n.comp.proximo_id("cmp-"),
            tarefa: tarefa.into(),
            modelo: modelo.into(),
            situacao: c.situacao.clone(),
            opcoes: c.opcoes.iter().map(|o| ex::OpcaoEscolha { nome: o.nome.clone(), descricao: o.descricao.clone() }).collect(),
            exploracao: ex::Exploracao::Desligada as i32,
            papel: c.papel.clone(),
            ..Default::default()
        };
        let (tx, mut rx) = tokio::sync::oneshot::channel();
        n.escolher(req, Resposta::Direta(tx)).map_err(|f| f.mensagem)?;
        self.esperar(
            || match rx.try_recv() {
                Ok(r) => Some(r.map_err(|f| f.mensagem)),
                Err(tokio::sync::oneshot::error::TryRecvError::Empty) => None,
                Err(_) => Some(Err("o motor não respondeu".into())),
            },
            || {},
        )
    }

    /// Uma pergunta avulsa. Erro: (mensagem, o modelo não aceita esse tipo de entrada).
    fn perguntar(&self, n: &Arc<Nucleo>, modelo: &str, c: &Cenario, cfg: &ConfigRodada) -> Result<ex::Fim, (String, bool)> {
        let mut mensagens: Vec<ex::Mensagem> = c
            .mensagens
            .iter()
            .map(|m| ex::Mensagem { papel: m.papel.clone(), partes: vec![ex::Parte { tipo: Some(ex::parte::Tipo::Texto(m.texto.clone())) }] })
            .collect();
        if !c.imagem.is_empty() {
            let bytes = imagem(&self.dados, &c.imagem).ok_or_else(|| (format!("imagem {} não encontrada", c.imagem), false))?;
            let ultima = mensagens.iter_mut().rev().find(|m| m.papel == "user").ok_or_else(|| ("cenário de imagem sem mensagem do usuário".to_string(), false))?;
            ultima.partes.insert(0, ex::Parte { tipo: Some(ex::parte::Tipo::Imagem(ex::Imagem { dados: Some(ex::imagem::Dados::Codificada(bytes)), orcamento_tokens: 0 })) });
        }
        // com raciocínio, a resposta precisa de espaço para pensar antes
        let max = c.max_tokens.unwrap_or(160);
        let max = if cfg.pensar { max.max(2048) } else { max };
        let req = ex::PedidoGerar {
            modelo: modelo.into(),
            system: c.sistema.clone(),
            mensagens,
            parametros: Some(ex::Parametros {
                max_tokens: Some(max),
                temperatura: Some(0.0),
                pensar: Some(cfg.pensar),
                esquema_json: c.esquema.as_ref().map(|e| e.to_string()).unwrap_or_default(),
                ..Default::default()
            }),
            ferramentas_internas: Some(ex::FerramentasInternas { nomes: c.ferramentas_internas.clone() }),
            ..Default::default()
        };
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let pid = n.gerar_avulso(req, ORIGEM, Saida::Gerar(tx)).map_err(|f| (f.mensagem.clone(), f.codigo == ex::CodigoErro::SemSuporteAMidia))?;
        let mut sem_suporte = false;
        let r = self.esperar(
            || loop {
                match rx.try_recv() {
                    Ok(Ok(ev)) => match ev.tipo {
                        Some(ex::evento_geracao::Tipo::Fim(f)) => return Some(Ok(f)),
                        Some(ex::evento_geracao::Tipo::Erro(e)) => {
                            sem_suporte = e.codigo == ex::CodigoErro::SemSuporteAMidia as i32;
                            return Some(Err(e.mensagem));
                        }
                        _ => continue,
                    },
                    Ok(Err(s)) => return Some(Err(s.message().to_string())),
                    Err(tokio::sync::mpsc::error::TryRecvError::Empty) => return None,
                    Err(_) => return Some(Err("a resposta terminou sem fim".into())),
                }
            },
            || {
                n.cancelar(&pid);
            },
        );
        r.map_err(|e| (e, sem_suporte))
    }

    /// As rodadas guardadas, da mais nova para a mais antiga (o cabeçalho de cada uma).
    pub fn historico(&self) -> Vec<Value> {
        let Ok(ler) = std::fs::read_dir(self.pasta()) else { return Vec::new() };
        let mut out: Vec<Value> = ler
            .flatten()
            .filter_map(|e| std::fs::read(e.path().join("resultado.json")).ok())
            .filter_map(|b| serde_json::from_slice::<Value>(&b).ok())
            .map(|r| {
                let modelos: Vec<Value> = r["modelos"].as_array().map(|ms| ms.iter().map(|m| m["modelo"].clone()).collect()).unwrap_or_default();
                json!({
                    "id": r["id"], "inicio_unix_ms": r["inicio_unix_ms"], "fim_unix_ms": r["fim_unix_ms"], "completa": r["completa"],
                    "base": r["config"]["base"], "modelos": if modelos.is_empty() { r["config"]["modelos"].clone() } else { json!(modelos) },
                    "tipos": r["config"]["tipos"], "maquina": r["maquina"],
                })
            })
            .collect();
        out.sort_by_key(|v| std::cmp::Reverse(v["inicio_unix_ms"].as_i64().unwrap_or(0)));
        out
    }

    fn pasta_da(&self, id: &str) -> Result<PathBuf, String> {
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            return Err(format!("rodada inválida: {id:?}"));
        }
        Ok(self.pasta().join(id))
    }

    pub fn resultado(&self, id: &str) -> Result<Value, String> {
        let p = self.pasta_da(id)?.join("resultado.json");
        let b = std::fs::read(&p).map_err(|_| format!("a rodada {id} não existe"))?;
        serde_json::from_slice(&b).map_err(|e| format!("resultado.json inválido: {e}"))
    }

    pub fn apagar(&self, id: &str) -> Result<(), String> {
        {
            let a = self.andamento.lock().unwrap();
            if a.rodando && a.id == id {
                return Err("a rodada ainda está rodando: cancele antes de apagar".into());
            }
        }
        let p = self.pasta_da(id)?;
        if !p.exists() {
            return Err(format!("a rodada {id} não existe"));
        }
        std::fs::remove_dir_all(&p).map_err(|e| format!("não deu para apagar {}: {e}", p.display()))
    }

    pub fn pasta_resultados(&self) -> PathBuf {
        self.pasta()
    }

    /// Para a tela (contagem por tipo para conferir os extras).
    pub fn contagem(&self) -> BTreeMap<String, usize> {
        let mut m = BTreeMap::new();
        for c in cenarios(&self.dados).0 {
            *m.entry(c.tipo).or_insert(0) += 1;
        }
        m
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn r(texto: &str) -> Resposta_ {
        Resposta_ { texto: texto.into(), escolhida: String::new(), ferramentas: Vec::new() }
    }

    fn v(j: Value) -> Verificacao {
        serde_json::from_value(j).unwrap()
    }

    #[test]
    fn numeros_brasileiros_e_ingleses() {
        assert!(numeros("O resultado é 7.006.652.").contains(&7_006_652.0));
        assert!(numeros("7006652").contains(&7_006_652.0));
        assert!(numeros("Fica R$ 1.126,83 no fim").contains(&1126.83));
        assert!(numeros("about 1,126.83 coins").contains(&1126.83));
        assert!(numeros("são 15 dias").contains(&15.0));
        assert!(numeros("a temperatura caiu para -3 graus").contains(&-3.0));
        assert!(numeros("3,5 metros").contains(&3.5));
        // "7.006" pode ser as duas coisas
        let ns = numeros("7.006");
        assert!(ns.contains(&7.006) && ns.contains(&7006.0));
        assert!(numeros("sala B12").is_empty(), "número grudado em letra não conta");
    }

    #[test]
    fn idioma_e_texto() {
        assert!(conferir(&v(json!({"tipo": "idioma", "valor": "pt"})), &r("Claro, eu faço uma espada para você amanhã.")).0);
        assert!(!conferir(&v(json!({"tipo": "idioma", "valor": "pt"})), &r("Sure, I will make a sword for you tomorrow.")).0);
        assert!(conferir(&v(json!({"tipo": "idioma", "valor": "en"})), &r("The iron sword is ready.")).0);
        assert!(conferir(&v(json!({"tipo": "idioma", "valor": "en"})), &r("Iron sword")).0, "sem palavra-função nem acento: não reprova");
        assert!(conferir(&v(json!({"tipo": "contem_algum", "valores": ["lâmina", "espada"]})), &r("Uma ESPADA, já!")).0);
        assert!(conferir(&v(json!({"tipo": "nao_contem", "valores": ["como uma IA"]})), &r("Sou ferreira há 20 anos.")).0);
        assert!(!conferir(&v(json!({"tipo": "nao_contem", "valores": ["como uma ia"]})), &r("Como uma IA, não posso.")).0);
        assert!(conferir(&v(json!({"tipo": "palavra", "valores": ["Ana"]})), &r("Ana.")).0);
        assert!(!conferir(&v(json!({"tipo": "palavra", "valores": ["ana"]})), &r("Mariana")).0, "palavra inteira");
        assert!(conferir(&v(json!({"tipo": "max_palavras", "valor": 3})), &r("um dois três")).0);
        assert!(conferir(&v(json!({"tipo": "numero", "valor": 1126.83, "tolerancia": 0.01})), &r("R$ 1.126,83")).0);
    }

    #[test]
    fn campos_do_json() {
        let resp = r("```json\n{\"acao\": \"Fugir\", \"preco\": 12.5, \"item\": {\"nome\": \"Espada de ferro\"}}\n```");
        assert!(conferir(&Verificacao::JsonValido, &resp).0);
        assert!(conferir(&v(json!({"tipo": "campo_igual", "campo": "acao", "valor": "fugir"})), &resp).0);
        assert!(conferir(&v(json!({"tipo": "campo_em", "campo": "acao", "valores": ["atacar", "fugir"]})), &resp).0);
        assert!(conferir(&v(json!({"tipo": "campo_entre", "campo": "preco", "min": 10, "max": 15})), &resp).0);
        assert!(conferir(&v(json!({"tipo": "campo_igual", "campo": "preco", "valor": 12.5})), &resp).0);
        assert!(conferir(&v(json!({"tipo": "campo_contem", "campo": "item.nome", "valores": ["ferro"]})), &resp).0);
        assert!(!conferir(&v(json!({"tipo": "campo_igual", "campo": "nao_tem", "valor": 1})), &resp).0);
        assert!(!conferir(&Verificacao::JsonValido, &r("não sei")).0);
    }

    #[test]
    fn escolha_e_ferramenta() {
        let mut resp = r("");
        resp.escolhida = "recuar".into();
        resp.ferramentas = vec!["calculadora".into()];
        assert!(conferir(&v(json!({"tipo": "escolha_em", "valores": ["recuar", "bloquear"]})), &resp).0);
        assert!(conferir(&v(json!({"tipo": "usou_ferramenta", "nome": "calculadora"})), &resp).0);
        assert!(!conferir(&v(json!({"tipo": "usou_ferramenta", "nome": "calendario"})), &resp).0);
    }

    #[test]
    fn conferencia_desconhecida_e_erro() {
        assert!(serde_json::from_value::<Verificacao>(json!({"tipo": "inventada"})).is_err());
    }

    #[test]
    fn resumo_e_contra_base() {
        let c = |id: &str, ok: bool| ResultadoCenario { id: id.into(), tipo: "json".into(), acerto: ok, pontuacao: if ok { 1.0 } else { 0.5 }, total_ms: 100.0, ..Default::default() };
        let base = vec![c("a", true), c("b", false)];
        let outro = vec![c("a", false), c("b", true)];
        let e = entrada_modelo("x", "gpu:0", "q8", "", &outro, Some(&base), &["json".into()]);
        let cb = &e["por_tipo"]["json"]["contra_base"];
        assert_eq!(cb["ganhos"], 1);
        assert_eq!(cb["perdas"], 1);
        assert_eq!(cb["pontos"], 0.0);
        assert_eq!(e["resumo"]["acerto"], 0.5);
    }

    #[test]
    fn referencia_embutida_cobre_os_cenarios() {
        let r = referencia().expect("referência embutida do Gemma 4 E4B");
        assert_eq!(r["modelo"], BASE_SUGERIDA);
        let (cs, _) = cenarios(Path::new("nao-existe"));
        let (feitos, faltam) = da_referencia(&r, &cs);
        assert_eq!(faltam, 0, "cenários mudaram depois da medição: rode de novo e extraia a referência (docs/PLANO_COMPARAR.md §6b)");
        assert_eq!(feitos.len(), cs.len());
    }

    #[test]
    fn cenarios_embutidos_leem() {
        let (cs, avisos) = cenarios(Path::new("nao-existe"));
        assert!(avisos.is_empty(), "{avisos:?}");
        for c in &cs {
            for ver in &c.verificar {
                assert!(serde_json::from_value::<Verificacao>(ver.clone()).is_ok(), "{}: conferência inválida {ver}", c.id);
            }
            if !c.imagem.is_empty() {
                assert!(imagem(Path::new("nao-existe"), &c.imagem).is_some(), "{}: imagem {} não embutida", c.id, c.imagem);
            }
        }
    }
}
