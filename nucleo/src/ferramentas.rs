//! Chamadas de ferramenta: o texto que o modelo escreveu para pedir uma ferramenta → (nome, argumentos em
//! JSON). Cada família escreve de um jeito (amostras tiradas dos `chat_template.jinja` dos modelos):
//! - **Gemma 4**: `<|tool_call>call:NOME{chave:valor,…}<tool_call|>` — texto entre `<|"|>`, chaves sem aspas,
//!   números e booleanos crus; um par de marcadores por chamada;
//! - **Qwen 3.5 e Granite 4.2** (XML): `<tool_call>\n<function=NOME>\n<parameter=CHAVE>\nvalor\n</parameter>\n…
//!   </function>\n</tool_call>` — o valor não diz o tipo (`5` pode ser texto): quem diz é o esquema da ferramenta;
//! - **Granite 4.0 / Hermes** (JSON): `<tool_call>\n{"name": "NOME", "arguments": {…}}\n</tool_call>`;
//! - **Ministral 3** (tekken v13): `[TOOL_CALLS]NOME[ARGS]{…}[TOOL_CALLS]NOME2[ARGS]{…}</s>` — não há marcador
//!   de fim: a captura vai do `[TOOL_CALLS]` ao fim do turno e pode trazer várias chamadas
//!   ([`interpretar_todas`]); também lê o v11 (`NOME[CALL_ID]ID[ARGS]{…}`) e o v7 (`[{"name", "arguments", "id"}]`);
//! - **Llama 3.x**: nenhum marcador — a resposta inteira é o JSON `{"name": "NOME", "parameters": {…}}`
//!   ([`chamadas_em_texto`] no fim da resposta; [`talvez_chamada_em_texto`] para segurar o texto enquanto isso);
//! - **Tucano 3** (Qwen3, template XML): às vezes escreve o bloco `<function=NOME>…</function>` sem o
//!   `<tool_call>` em volta — a resposta inteira é o XML, lida como o JSON do Llama — e, no 1,5B, o parâmetro
//!   como `<cidade>Curitiba</cidade>` em vez de `<parameter=cidade>`: vale se a chave for do esquema.
//!
//! Os argumentos saem sempre como objeto JSON, com os tipos acertados pelo esquema da ferramenta quando o
//! modelo escreveu `"3"` para um inteiro (ou o XML, que não tem tipo). Entrada malformada nunca derruba:
//! o que não se entende fica de fora.

use protocolo::externo as ex;
use serde_json::{Map, Value};

const ASPAS: &str = "<|\"|>";
/// Ministral: abre cada chamada; separa o nome dos argumentos; (v11) separa o nome do id da chamada.
const MISTRAL_CHAMADA: &str = "[TOOL_CALLS]";
const MISTRAL_ARGS: &str = "[ARGS]";
const MISTRAL_ID: &str = "[CALL_ID]";
/// Llama 3.x: o token (especial) que abre código/chamada — só chega ao texto se o laço o deixar passar.
const LLAMA_PYTHON: &str = "<|python_tag|>";
/// Qwen 3.5, Granite 4.2, Tucano 3: abre o bloco XML de uma chamada.
const FUNCAO_XML: &str = "<function=";
/// Aninhamento máximo no formato do Gemma: o leitor é recursivo e uma saída degenerada (`[[[[…`) não pode
/// estourar a pilha. (O `serde_json` já para sozinho em 128.)
const FUNDO_MAX: usize = 64;
/// As chaves que um objeto de chamada em JSON pode ter. No texto solto (Llama), objeto com outra chave é dado,
/// não chamada.
const CHAVES_DE_CHAMADA: [&str; 6] = ["name", "arguments", "parameters", "type", "function", "id"];

/// O que o modelo escreveu entre os marcadores de chamada → (nome, argumentos em JSON): a primeira chamada
/// (ver [`interpretar_todas`]). `ferramentas` dá o tipo de cada parâmetro.
pub fn interpretar(bruta: &str, ferramentas: &[ex::Ferramenta]) -> Option<(String, String)> {
    interpretar_todas(bruta, ferramentas).into_iter().next()
}

/// Todas as chamadas de uma captura, em qualquer formato com marcador (Gemma, XML do Qwen/Granite 4.2, JSON
/// do Hermes/Granite 4.0, Ministral com várias `[TOOL_CALLS]`), na ordem em que vieram. Não filtra pelas
/// ferramentas oferecidas (o marcador já diz que é chamada); `ferramentas` só dá os tipos. Lê até onde
/// entende: uma chamada quebrada no fim (o modelo parou no meio) não apaga as anteriores.
pub fn interpretar_todas(bruta: &str, ferramentas: &[ex::Ferramenta]) -> Vec<(String, String)> {
    let t = bruta.trim();
    let achadas = if t.starts_with("call:") {
        gemma(t)
    } else if !t.starts_with(['{', '[']) && t.contains("<function=") {
        qwen_xml(t, ferramentas)
    } else {
        sequencia(t, false).0
    };
    finalizar(achadas, ferramentas)
}

/// Llama 3.x (e qualquer modelo sem marcador de chamada): a resposta INTEIRA é uma ou mais chamadas em JSON —
/// `{"name": "NOME", "parameters": {…}}`, soltas (separadas por espaço, quebra de linha, `;` ou `,`) ou numa
/// lista, com ou sem `<|python_tag|>` na frente e cerca ```json em volta. Só vale se toda a resposta for isso,
/// cada objeto só tiver chaves de chamada e todo nome for de uma ferramenta oferecida: texto comum (mesmo com
/// chaves ou JSON no meio) nunca vira chamada, e sem ferramentas oferecidas nada vira. Vazio = é texto.
pub fn chamadas_em_texto(texto: &str, ferramentas: &[ex::Ferramenta]) -> Vec<(String, String)> {
    if ferramentas.is_empty() {
        return Vec::new();
    }
    let t = sem_embrulho(texto);
    let (achadas, inteiro) = match xml_solto(t, ferramentas) {
        Some(achadas) => (achadas, true),
        None => sequencia(t, true),
    };
    let oferecida = |nome: &str| ferramentas.iter().any(|f| f.nome == nome);
    if !inteiro || achadas.is_empty() || !achadas.iter().all(|(nome, _)| oferecida(nome.trim())) {
        return Vec::new();
    }
    let n = achadas.len();
    let finais = finalizar(achadas, ferramentas);
    // tudo ou nada: uma chamada descartada (argumentos que não são objeto) desqualifica a resposta inteira
    if finais.len() == n { finais } else { Vec::new() }
}

/// Para o laço segurar os deltas de quem chama ferramenta sem marcador (Llama): o começo da resposta ainda pode
/// ser uma chamada em JSON? `true` = segure (indefinido ou com cara de chamada); `false` = é texto: solte o que
/// segurou e pare de perguntar nesta resposta. Olha só o começo — `{` ou `[{` (depois de espaços,
/// `<|python_tag|>` e cerca ```json), a primeira chave (`name`, `type`, `function`…) e, sendo `name`, se o nome
/// (mesmo pela metade) é de uma ferramenta oferecida. Quem decide no fim é [`chamadas_em_texto`].
pub fn talvez_chamada_em_texto(inicio: &str, ferramentas: &[ex::Ferramenta]) -> bool {
    if ferramentas.is_empty() {
        return false;
    }
    let mut s = inicio.trim_start();
    // XML solto (Tucano 3): `<function=NOME>` com o nome de uma ferramenta oferecida
    if let Some(r) = s.strip_prefix(FUNCAO_XML) {
        return match r.find('>') {
            Some(fim) => ferramentas.iter().any(|f| f.nome == r[..fim].trim()),
            None => ferramentas.iter().any(|f| f.nome.starts_with(r.trim_start())),
        };
    }
    if s.len() > 1 && FUNCAO_XML.starts_with(s) {
        return true;
    }
    if let Some(r) = s.strip_prefix(LLAMA_PYTHON) {
        s = r.trim_start();
    } else if LLAMA_PYTHON.starts_with(s) {
        return true; // vazio ou `<|python…` pela metade
    }
    if let Some(r) = s.strip_prefix("```") {
        s = r.trim_start_matches(|c: char| c.is_ascii_alphanumeric()).trim_start();
    } else if "```".starts_with(s) {
        return true;
    }
    let s = s.strip_prefix('[').map_or(s, str::trim_start);
    if s.is_empty() {
        return true;
    }
    let Some(s) = s.strip_prefix('{').map(str::trim_start) else { return false };
    if s.is_empty() {
        return true;
    }
    let Some(s) = s.strip_prefix('"') else { return false };
    let Some(fim) = s.find('"') else {
        return CHAVES_DE_CHAMADA.iter().any(|c| c.starts_with(s));
    };
    let chave = &s[..fim];
    if !CHAVES_DE_CHAMADA.contains(&chave) {
        return false;
    }
    if chave != "name" {
        return true;
    }
    let s = s[fim + 1..].trim_start();
    let Some(s) = s.strip_prefix(':').map(str::trim_start) else { return s.is_empty() };
    if s.is_empty() {
        return true;
    }
    let Some(s) = s.strip_prefix('"') else { return false };
    match s.find('"') {
        Some(fim) => ferramentas.iter().any(|f| f.nome == s[..fim]),
        None => ferramentas.iter().any(|f| f.nome.starts_with(s)),
    }
}

/// Tucano 3: a resposta inteira é uma ou mais `<function=NOME>…</function>` (sem o `<tool_call>` em volta, ou
/// com ele escrito no texto). `None` = não é esse formato; `Some` com o que leu se o texto inteiro for isso.
fn xml_solto(t: &str, ferramentas: &[ex::Ferramenta]) -> Option<Vec<(String, Value)>> {
    let t = t.strip_prefix("<tool_call>").unwrap_or(t).trim_start();
    if !t.starts_with(FUNCAO_XML) {
        return None;
    }
    let fim = t.trim_end().strip_suffix("</tool_call>").unwrap_or(t).trim_end();
    if !fim.ends_with("</function>") {
        return Some(Vec::new());
    }
    Some(qwen_xml(fim, ferramentas))
}

/// Tira o que pode embrulhar uma chamada em texto: espaços, `<|python_tag|>` e a cerca ```json … ```.
fn sem_embrulho(texto: &str) -> &str {
    let t = texto.trim();
    let t = t.strip_prefix(LLAMA_PYTHON).unwrap_or(t).trim();
    match t.strip_prefix("```") {
        Some(r) => {
            let r = r.trim_start_matches(|c: char| c.is_ascii_alphanumeric()).trim();
            r.strip_suffix("```").unwrap_or(r).trim()
        }
        None => t,
    }
}

/// Uma ou mais chamadas em sequência — objetos JSON `{"name", "arguments"|"parameters"}` (soltos ou em lista)
/// e, fora do modo `estrito`, o formato do Mistral `NOME[ARGS]{…}` / `NOME[CALL_ID]ID[ARGS]{…}` com
/// `[TOOL_CALLS]` entre as chamadas. Lê na ordem e para no primeiro pedaço que não entende: devolve o que leu
/// e se o texto inteiro era só isso. O JSON é lido valor a valor (nunca cortando o texto em `[ARGS]` ou
/// `[TOOL_CALLS]`), então um argumento de texto que contenha essas palavras não parte a chamada.
fn sequencia(t: &str, estrito: bool) -> (Vec<(String, Value)>, bool) {
    let mut achadas = Vec::new();
    let mut resto = t;
    loop {
        resto = pular_separadores(resto, !estrito);
        if resto.is_empty() {
            return (achadas, true);
        }
        if resto.starts_with(['{', '[']) {
            let Some((valor, depois)) = primeiro_json(resto) else { return (achadas, false) };
            let objetos = match valor {
                Value::Array(a) => a,
                o => vec![o],
            };
            if objetos.is_empty() {
                return (achadas, false);
            }
            for o in &objetos {
                match chamada_de_objeto(o, estrito) {
                    Some(c) => achadas.push(c),
                    None => return (achadas, false),
                }
            }
            resto = depois;
            continue;
        }
        if estrito {
            return (achadas, false);
        }
        // Mistral: NOME[ARGS]{…} (tekken v13) ou NOME[CALL_ID]ID[ARGS]{…} (v11)
        let Some(i) = resto.find(MISTRAL_ARGS) else { return (achadas, false) };
        let nome = resto[..i].split(MISTRAL_ID).next().unwrap_or_default().trim();
        if !nome_valido(nome) {
            return (achadas, false);
        }
        let Some((args, depois)) = primeiro_json(&resto[i + MISTRAL_ARGS.len()..]) else { return (achadas, false) };
        let Some(args) = argumentos(Some(&args)) else { return (achadas, false) };
        achadas.push((nome.to_string(), args));
        resto = depois;
    }
}

/// Espaço, quebra de linha, `;` e `,` entre chamadas — e, com `mistral`, o `[TOOL_CALLS]` que abre cada uma.
fn pular_separadores(mut s: &str, mistral: bool) -> &str {
    loop {
        s = s.trim_start_matches(|c: char| c.is_whitespace() || c == ';' || c == ',');
        match s.strip_prefix(MISTRAL_CHAMADA) {
            Some(r) if mistral => s = r,
            _ => return s,
        }
    }
}

/// O primeiro valor JSON do começo de `s` e o que sobra depois dele (a sobra não precisa ser JSON).
fn primeiro_json(s: &str) -> Option<(Value, &str)> {
    let mut fluxo = serde_json::Deserializer::from_str(s).into_iter::<Value>();
    let v = fluxo.next()?.ok()?;
    Some((v, s.get(fluxo.byte_offset()..)?))
}

/// `{"name": …, "arguments"|"parameters": …}`, `{"type": "function", "name": …}` ou o do OpenAI
/// `{"type": "function", "function": {"name", "arguments"}}`. `estrito`: outra chave = não é chamada.
fn chamada_de_objeto(o: &Value, estrito: bool) -> Option<(String, Value)> {
    let m = o.as_object()?;
    if estrito && m.keys().any(|k| !CHAVES_DE_CHAMADA.contains(&k.as_str())) {
        return None;
    }
    if let (None, Some(f @ Value::Object(_))) = (m.get("name"), m.get("function")) {
        return chamada_de_objeto(f, estrito);
    }
    let nome = m.get("name").or_else(|| m.get("function"))?.as_str()?;
    let args = argumentos(m.get("arguments").or_else(|| m.get("parameters")))?;
    Some((nome.to_string(), args))
}

/// Os argumentos como valor: ausentes ou nulos = `{}`; em texto (o `arguments` do OpenAI é uma string JSON) são
/// lidos — texto que não é JSON = chamada inválida.
fn argumentos(a: Option<&Value>) -> Option<Value> {
    match a {
        None | Some(Value::Null) => Some(Value::Object(Map::new())),
        Some(Value::String(s)) if s.trim().is_empty() => Some(Value::Object(Map::new())),
        Some(Value::String(s)) => serde_json::from_str(s).ok(),
        Some(v) => Some(v.clone()),
    }
}

/// Nome conferido, argumentos sempre objeto JSON (nulo = `{}`; outra coisa descarta a chamada) e tipos
/// acertados pelo esquema da ferramenta.
fn finalizar(achadas: Vec<(String, Value)>, ferramentas: &[ex::Ferramenta]) -> Vec<(String, String)> {
    achadas
        .into_iter()
        .filter_map(|(nome, args)| {
            let nome = nome.trim();
            let args = match args {
                Value::Null => Value::Object(Map::new()),
                Value::Object(o) => Value::Object(o),
                _ => return None,
            };
            nome_valido(nome).then(|| (nome.to_string(), coagir(args, &esquema_de(nome, ferramentas)).to_string()))
        })
        .collect()
}

/// Nome de ferramenta plausível: não vazio, curto, sem espaço nem pontuação de sintaxe — o que sobra de uma
/// leitura que deu errado não passa por nome.
fn nome_valido(nome: &str) -> bool {
    !nome.is_empty() && nome.len() <= 256 && !nome.chars().any(|c| c.is_whitespace() || c.is_control() || "{}[]()<>\"'`,;=".contains(c))
}

/// O JSON Schema dos argumentos da ferramenta (nulo se ela não foi oferecida ou o esquema não é JSON).
fn esquema_de(nome: &str, ferramentas: &[ex::Ferramenta]) -> Value {
    ferramentas.iter().find(|f| f.nome == nome).and_then(|f| serde_json::from_str(&f.parametros_json).ok()).unwrap_or(Value::Null)
}

/// Os tipos que o esquema aceita (`"type": "x"` ou `"type": ["x", "null"]`); vazio = o esquema não diz.
fn tipos_do_esquema(esquema: &Value) -> Vec<&str> {
    match esquema.get("type") {
        Some(Value::String(t)) => vec![t.as_str()],
        Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    }
}

fn combina(v: &Value, tipo: &str) -> bool {
    match tipo {
        "string" => v.is_string(),
        "integer" | "number" => v.is_number(),
        "boolean" => v.is_boolean(),
        "object" => v.is_object(),
        "array" => v.is_array(),
        "null" => v.is_null(),
        _ => false,
    }
}

/// Acerta os tipos pelo esquema, de fora para dentro (`properties` dos objetos, `items` das listas): texto
/// onde o esquema pede número/booleano/objeto/lista vira esse valor se for JSON dele (`"3"` → `3`,
/// `"{\"a\":1}"` → objeto); número ou booleano onde o esquema só aceita texto vira texto (`80000` → `"80000"`).
/// O resto fica como veio — inclusive tudo quando o esquema não diz o tipo.
fn coagir(v: Value, esquema: &Value) -> Value {
    let tipos = tipos_do_esquema(esquema);
    let so_texto = !tipos.is_empty() && tipos.iter().all(|t| *t == "string");
    let v = match v {
        Value::String(s) if !tipos.is_empty() && !tipos.contains(&"string") => match serde_json::from_str::<Value>(s.trim()) {
            Ok(x) if tipos.iter().any(|t| combina(&x, t)) => x,
            _ => Value::String(s),
        },
        Value::Number(n) if so_texto => Value::String(n.to_string()),
        Value::Bool(b) if so_texto => Value::String(b.to_string()),
        outro => outro,
    };
    match v {
        Value::Object(o) => Value::Object(
            o.into_iter()
                .map(|(k, x)| {
                    let x = coagir(x, &esquema["properties"][k.as_str()]);
                    (k, x)
                })
                .collect(),
        ),
        Value::Array(a) => Value::Array(a.into_iter().map(|x| coagir(x, &esquema["items"])).collect()),
        outro => outro,
    }
}

/// `call:NOME{…}` — uma ou mais em seguida (o template põe uma por par de marcadores, mas não custa ler mais).
fn gemma(t: &str) -> Vec<(String, Value)> {
    let mut achadas = Vec::new();
    let mut resto = t;
    while let Some(r) = resto.trim_start_matches(|c: char| c.is_whitespace() || c == ',' || c == ';').strip_prefix("call:") {
        let Some(i) = r.find('{') else { break };
        let mut l = Leitor { s: &r[i..] };
        let Some(v) = l.valor(0) else { break };
        if !v.is_object() {
            break;
        }
        achadas.push((r[..i].to_string(), v));
        resto = l.s;
    }
    achadas
}

/// O formato de argumentos do Gemma 4 (o `format_argument` do template).
struct Leitor<'a> {
    s: &'a str,
}

impl Leitor<'_> {
    fn pular(&mut self) {
        self.s = self.s.trim_start();
    }
    fn texto(&mut self) -> Option<String> {
        let resto = self.s.strip_prefix(ASPAS)?;
        let fim = resto.find(ASPAS)?;
        let t = resto[..fim].to_string();
        self.s = &resto[fim + ASPAS.len()..];
        Some(t)
    }
    fn valor(&mut self, fundo: usize) -> Option<Value> {
        if fundo > FUNDO_MAX {
            return None;
        }
        self.pular();
        if self.s.starts_with(ASPAS) {
            return self.texto().map(Value::String);
        }
        if let Some(r) = self.s.strip_prefix('{') {
            self.s = r;
            let mut o = Map::new();
            loop {
                self.pular();
                if let Some(r) = self.s.strip_prefix('}') {
                    self.s = r;
                    return Some(Value::Object(o));
                }
                let chave = if self.s.starts_with(ASPAS) {
                    self.texto()?
                } else {
                    let i = self.s.find(':')?;
                    let c = self.s[..i].trim().to_string();
                    self.s = &self.s[i..];
                    c
                };
                self.pular();
                self.s = self.s.strip_prefix(':')?;
                let v = self.valor(fundo + 1)?;
                o.insert(chave, v);
                self.pular();
                if let Some(r) = self.s.strip_prefix(',') {
                    self.s = r;
                }
            }
        }
        if let Some(r) = self.s.strip_prefix('[') {
            self.s = r;
            let mut a = Vec::new();
            loop {
                self.pular();
                if let Some(r) = self.s.strip_prefix(']') {
                    self.s = r;
                    return Some(Value::Array(a));
                }
                a.push(self.valor(fundo + 1)?);
                self.pular();
                if let Some(r) = self.s.strip_prefix(',') {
                    self.s = r;
                }
            }
        }
        // literal: número, booleano, null — ou texto sem aspas
        let fim = self.s.find([',', '}', ']']).unwrap_or(self.s.len());
        let lit = self.s[..fim].trim();
        self.s = &self.s[fim..];
        if lit.is_empty() {
            return None;
        }
        Some(serde_json::from_str(lit).unwrap_or_else(|_| Value::String(lit.to_string())))
    }
}

/// `<function=NOME><parameter=CHAVE>valor</parameter>…</function>` — uma ou mais. O valor é texto cru: com
/// tipo no esquema fica texto e o [`coagir`] acerta; sem tipo, o que for JSON válido vira o valor JSON (`2` →
/// número).
fn qwen_xml(s: &str, ferramentas: &[ex::Ferramenta]) -> Vec<(String, Value)> {
    const FUNCAO: &str = FUNCAO_XML;
    const PARAMETRO: &str = "<parameter=";
    let mut achadas = Vec::new();
    let mut resto = s;
    while let Some(i) = resto.find(FUNCAO) {
        let r = &resto[i + FUNCAO.len()..];
        let Some(fim_nome) = r.find('>') else { break };
        let nome = r[..fim_nome].trim().to_string();
        let depois = &r[fim_nome + 1..];
        // o bloco vai até `</function>` (ou até a próxima função, se o modelo esqueceu de fechar)
        let fim = [depois.find("</function>"), depois.find(FUNCAO)].into_iter().flatten().min().unwrap_or(depois.len());
        let esquema = esquema_de(&nome, ferramentas);
        let mut o = Map::new();
        let mut corpo = &depois[..fim];
        while let Some(j) = corpo.find(PARAMETRO) {
            let p = &corpo[j + PARAMETRO.len()..];
            let Some(fim_chave) = p.find('>') else { break };
            let chave = p[..fim_chave].trim().to_string();
            let valor = &p[fim_chave + 1..];
            let fim_valor = [valor.find("</parameter>"), valor.find(PARAMETRO)].into_iter().flatten().min().unwrap_or(valor.len());
            let texto = valor[..fim_valor].trim_matches('\n');
            let v = if tipos_do_esquema(&esquema["properties"][chave.as_str()]).is_empty() {
                serde_json::from_str(texto).unwrap_or_else(|_| Value::String(texto.to_string()))
            } else {
                Value::String(texto.to_string())
            };
            o.insert(chave, v);
            corpo = &valor[fim_valor..];
        }
        // Tucano 3 1,5B: `<cidade>Curitiba</cidade>` — só as chaves do esquema, e só se não veio `<parameter=`
        if o.is_empty()
            && let Some(props) = esquema["properties"].as_object()
        {
            let corpo = &depois[..fim];
            for (chave, prop) in props {
                let (abre, fecha) = (format!("<{chave}>"), format!("</{chave}>"));
                let Some(i) = corpo.find(&abre) else { continue };
                let valor = &corpo[i + abre.len()..];
                let Some(j) = valor.find(&fecha) else { continue };
                let texto = valor[..j].trim_matches('\n');
                let v = if tipos_do_esquema(prop).is_empty() {
                    serde_json::from_str(texto).unwrap_or_else(|_| Value::String(texto.to_string()))
                } else {
                    Value::String(texto.to_string())
                };
                o.insert(chave.clone(), v);
            }
        }
        achadas.push((nome, Value::Object(o)));
        resto = &depois[fim..];
    }
    achadas
}

#[cfg(test)]
mod testes {
    use super::*;
    use serde_json::json;

    fn args(s: &str) -> Value {
        serde_json::from_str(s).unwrap()
    }

    /// As chamadas com os argumentos como valor, para comparar sem depender da ordem das chaves no texto.
    fn lidas(v: Vec<(String, String)>) -> Vec<(String, Value)> {
        v.into_iter().map(|(n, a)| (n, args(&a))).collect()
    }

    fn ferramenta(nome: &str, esquema: &str) -> ex::Ferramenta {
        ex::Ferramenta { nome: nome.into(), parametros_json: esquema.into(), ..Default::default() }
    }

    /// As mesmas ferramentas usadas para gerar as amostras com o `apply_chat_template` de cada modelo.
    fn oferecidas() -> Vec<ex::Ferramenta> {
        vec![
            ferramenta(
                "clima",
                r#"{"type":"object","properties":{"cidade":{"type":"string"},"dias":{"type":"integer"},"detalhe":{"type":"object"},"cep":{"type":"string"}},"required":["cidade"]}"#,
            ),
            ferramenta("somar", r#"{"type":"object","properties":{"a":{"type":"number"},"b":{"type":"number"}}}"#),
        ]
    }

    fn clima_sp() -> (String, Value) {
        ("clima".into(), json!({"cidade": "São Paulo, \"SP\"", "dias": 3, "detalhe": {"chuva": true, "horas": [6, 12]}}))
    }

    fn somar(a: Value, b: Value) -> (String, Value) {
        ("somar".into(), json!({"a": a, "b": b}))
    }

    #[test]
    fn gemma_com_textos_numeros_e_aninhados() {
        let (n, a) =
            interpretar(r#"call:clima{cidade:<|"|>São Paulo, SP<|"|>,dias:3,detalhe:{chuva:true,unidade:<|"|>c<|"|>},horas:[6,12]}"#, &[])
                .unwrap();
        assert_eq!(n, "clima");
        assert_eq!(
            args(&a),
            serde_json::json!({"cidade": "São Paulo, SP", "dias": 3, "detalhe": {"chuva": true, "unidade": "c"}, "horas": [6, 12]})
        );
        let (n, a) = interpretar("call:agora{}", &[]).unwrap();
        assert_eq!((n.as_str(), args(&a)), ("agora", serde_json::json!({})));
    }

    #[test]
    fn qwen_xml_com_tipos_do_esquema() {
        let f = ex::Ferramenta {
            nome: "clima".into(),
            parametros_json:
                r#"{"type":"object","properties":{"cidade":{"type":"string"},"dias":{"type":"integer"},"cep":{"type":"string"}}}"#.into(),
            ..Default::default()
        };
        let bruta = "\n<function=clima>\n<parameter=cidade>\nCuritiba\n</parameter>\n<parameter=dias>\n2\n</parameter>\n<parameter=cep>\n80000\n</parameter>\n</function>\n";
        let (n, a) = interpretar(bruta, &[f]).unwrap();
        assert_eq!(n, "clima");
        assert_eq!(args(&a), serde_json::json!({"cidade": "Curitiba", "dias": 2, "cep": "80000"}));
    }

    #[test]
    fn json_hermes() {
        let (n, a) = interpretar(r#" {"name": "somar", "arguments": {"a": 1, "b": 2}} "#, &[]).unwrap();
        assert_eq!((n.as_str(), args(&a)), ("somar", serde_json::json!({"a": 1, "b": 2})));
        assert!(interpretar("bobagem", &[]).is_none());
    }

    /// Gemma 4 (`gemma-4-E2B-it`): `…<|tool_call>call:clima{cidade:<|"|>Brasília – "DF" ç<|"|>}<tool_call|>
    /// <|tool_call>call:somar{a:2,b:3}<tool_call|>…` — uma chamada por par de marcadores.
    #[test]
    fn gemma_amostra_real_e_duas_na_mesma_captura() {
        let f = oferecidas();
        assert_eq!(
            lidas(interpretar_todas(r#"call:clima{cidade:<|"|>Brasília – "DF" ç<|"|>}"#, &f)),
            vec![("clima".into(), json!({"cidade": "Brasília – \"DF\" ç"}))]
        );
        assert_eq!(lidas(interpretar_todas("call:somar{a:2,b:3}", &f)), vec![somar(json!(2), json!(3))]);
        let duas = r#"call:clima{cidade:<|"|>Recife<|"|>}call:somar{a:2,b:3}"#;
        assert_eq!(lidas(interpretar_todas(duas, &f)), vec![("clima".into(), json!({"cidade": "Recife"})), somar(json!(2), json!(3))]);
    }

    /// Qwen 3.5 (0.8B e 4B) e Granite 4.2 escrevem o mesmo XML; entre `<tool_call>` (id 248058 no Qwen, 100270 no
    /// Granite) e `</tool_call>` (248059 / 100271) fica exatamente isto.
    #[test]
    fn qwen35_e_granite42_xml_amostra_real() {
        let f = oferecidas();
        let clima = "\n<function=clima>\n<parameter=cidade>\nSão Paulo, \"SP\"\n</parameter>\n<parameter=dias>\n3\n</parameter>\n<parameter=detalhe>\n{\"chuva\": true, \"horas\": [6, 12]}\n</parameter>\n</function>\n";
        let soma = "\n<function=somar>\n<parameter=a>\n1.5\n</parameter>\n<parameter=b>\n-2\n</parameter>\n</function>\n";
        assert_eq!(lidas(interpretar_todas(clima, &f)), vec![clima_sp()]);
        assert_eq!(lidas(interpretar_todas(soma, &f)), vec![somar(json!(1.5), json!(-2))]);
        // duas funções numa captura só (o modelo esqueceu de fechar/abrir o marcador): as duas saem
        assert_eq!(lidas(interpretar_todas(&format!("{clima}{soma}"), &f)), vec![clima_sp(), somar(json!(1.5), json!(-2))]);
        let unicode = "\n<function=clima>\n<parameter=cidade>\nBrasília – \"DF\" ç\n</parameter>\n</function>\n";
        assert_eq!(lidas(interpretar_todas(unicode, &f)), vec![("clima".into(), json!({"cidade": "Brasília – \"DF\" ç"}))]);
    }

    /// Granite 4.0 (`granite-4.0-1b`): `<tool_call>\n{"name": …, "arguments": …}\n</tool_call>`, marcadores
    /// 100270/100271.
    #[test]
    fn granite40_json_amostra_real() {
        let f = oferecidas();
        let clima = "\n{\"name\": \"clima\", \"arguments\": {\"cidade\": \"São Paulo, \\\"SP\\\"\", \"dias\": 3, \"detalhe\": {\"chuva\": true, \"horas\": [6, 12]}}}\n";
        assert_eq!(lidas(interpretar_todas(clima, &f)), vec![clima_sp()]);
        assert_eq!(
            lidas(interpretar_todas("\n{\"name\": \"somar\", \"arguments\": {\"a\": 1.5, \"b\": -2}}\n", &f)),
            vec![somar(json!(1.5), json!(-2))]
        );
        // `arguments` como texto JSON (OpenAI)
        assert_eq!(
            lidas(interpretar_todas(r#"{"name": "somar", "arguments": "{\"a\": 1, \"b\": 2}"}"#, &f)),
            vec![somar(json!(1), json!(2))]
        );
    }

    /// Ministral 3 (tekken v13): `[/INST][TOOL_CALLS]clima[ARGS]{…}[TOOL_CALLS]somar[ARGS]{…}</s>` —
    /// `[TOOL_CALLS]`=9, `[ARGS]`=32 (especiais). A captura começa depois do primeiro `[TOOL_CALLS]` e vai ao fim
    /// do turno.
    #[test]
    fn ministral_varias_chamadas_numa_captura() {
        let f = oferecidas();
        let real = r#"clima[ARGS]{"cidade": "São Paulo, \"SP\"", "dias": 3, "detalhe": {"chuva": true, "horas": [6, 12]}}[TOOL_CALLS]somar[ARGS]{"a": 1.5, "b": -2}"#;
        let esperado = vec![clima_sp(), somar(json!(1.5), json!(-2))];
        assert_eq!(lidas(interpretar_todas(real, &f)), esperado);
        // com o `[TOOL_CALLS]` inicial e o `</s>` final dentro da captura
        assert_eq!(lidas(interpretar_todas(&format!("[TOOL_CALLS]{real}</s>"), &f)), esperado);
        let real2 = r#"clima[ARGS]{"cidade": "Brasília – \"DF\" ç"}[TOOL_CALLS]somar[ARGS]{"a": 2, "b": 3}"#;
        assert_eq!(
            lidas(interpretar_todas(real2, &f)),
            vec![("clima".into(), json!({"cidade": "Brasília – \"DF\" ç"})), somar(json!(2), json!(3))]
        );
        // `interpretar` continua devolvendo a primeira
        assert_eq!(interpretar(real2, &f).map(|(n, _)| n).as_deref(), Some("clima"));
    }

    #[test]
    fn ministral_formatos_antigos_e_marcadores_dentro_do_texto() {
        let f = oferecidas();
        // v11: NOME[CALL_ID]ID[ARGS]{…}
        assert_eq!(
            lidas(interpretar_todas(r#"clima[CALL_ID]abc123XYZ[ARGS]{"cidade": "Recife"}"#, &f)),
            vec![("clima".into(), json!({"cidade": "Recife"}))]
        );
        // v7: lista JSON com id
        let v7 = r#"[{"name": "somar", "arguments": {"a": 2, "b": 3}, "id": "abc123XYZ"}, {"name": "clima", "arguments": {"cidade": "Natal"}, "id": "def456UVW"}]"#;
        assert_eq!(lidas(interpretar_todas(v7, &f)), vec![somar(json!(2), json!(3)), ("clima".into(), json!({"cidade": "Natal"}))]);
        // um argumento de texto com `[ARGS]` e `[TOOL_CALLS]` escritos não parte a chamada
        let f2 = vec![ferramenta("escrever", r#"{"type":"object","properties":{"texto":{"type":"string"}}}"#)];
        let bruta = r#"escrever[ARGS]{"texto": "use [ARGS] e [TOOL_CALLS] assim: {\"a\": 1}"}[TOOL_CALLS]somar[ARGS]{"a": 2, "b": 3}"#;
        assert_eq!(
            lidas(interpretar_todas(bruta, &f2)),
            vec![("escrever".into(), json!({"texto": "use [ARGS] e [TOOL_CALLS] assim: {\"a\": 1}"})), somar(json!(2), json!(3))]
        );
        // o modelo parou no meio da segunda: a primeira fica
        assert_eq!(
            lidas(interpretar_todas(r#"somar[ARGS]{"a": 2, "b": 3}[TOOL_CALLS]clima[ARGS]{"cidade": "Re"#, &f)),
            vec![somar(json!(2), json!(3))]
        );
    }

    /// Llama 3.2 (1B e 3B): sem marcador; o template põe a chamada como
    /// `<|start_header_id|>assistant<|end_header_id|>\n\n{"name": "clima", "parameters": {…}}<|eot_id|>`.
    #[test]
    fn llama_json_em_texto_amostra_real() {
        let f = oferecidas();
        let real =
            r#"{"name": "clima", "parameters": {"cidade": "São Paulo, \"SP\"", "dias": 3, "detalhe": {"chuva": true, "horas": [6, 12]}}}"#;
        assert_eq!(lidas(chamadas_em_texto(real, &f)), vec![clima_sp()]);
        let real2 = r#"{"name": "clima", "parameters": {"cidade": "Brasília – \"DF\" ç"}}"#;
        assert_eq!(lidas(chamadas_em_texto(real2, &f)), vec![("clima".into(), json!({"cidade": "Brasília – \"DF\" ç"}))]);
        // embrulhos: espaços, <|python_tag|>, cerca ```json
        assert_eq!(lidas(chamadas_em_texto(&format!("\n  {real}  \n"), &f)), vec![clima_sp()]);
        assert_eq!(lidas(chamadas_em_texto(&format!("<|python_tag|>{real}"), &f)), vec![clima_sp()]);
        assert_eq!(lidas(chamadas_em_texto(&format!("```json\n{real}\n```"), &f)), vec![clima_sp()]);
        // outras formas que o Llama usa
        let tipo = r#"{"type": "function", "name": "somar", "parameters": {"a": 1, "b": 2}}"#;
        assert_eq!(lidas(chamadas_em_texto(tipo, &f)), vec![somar(json!(1), json!(2))]);
        let openai = r#"{"type": "function", "function": {"name": "somar", "arguments": {"a": 1, "b": 2}}}"#;
        assert_eq!(lidas(chamadas_em_texto(openai, &f)), vec![somar(json!(1), json!(2))]);
    }

    /// Tucano 3 (saídas reais, gulosas, com a ferramenta `clima` oferecida pelo template oficial): o 4B esqueceu o
    /// `<tool_call>` em volta; o 1,5B escreveu o parâmetro como `<cidade>`.
    #[test]
    fn tucano3_xml_solto_e_parametro_pela_chave() {
        let f = oferecidas();
        let sem_embrulho = "<function=clima>\n<parameter=cidade>Curitiba</parameter>\n</function>\n";
        assert_eq!(lidas(chamadas_em_texto(sem_embrulho, &f)), vec![("clima".into(), json!({"cidade": "Curitiba"}))]);
        let pela_chave = "\n<function=clima>\n<cidade>Curitiba</cidade>\n<dias>2</dias>\n</function>\n";
        assert_eq!(lidas(interpretar_todas(pela_chave, &f)), vec![("clima".into(), json!({"cidade": "Curitiba", "dias": 2}))]);
        assert_eq!(lidas(chamadas_em_texto(&format!("<tool_call>{pela_chave}</tool_call>"), &f)).len(), 1);
        // chave fora do esquema não vira argumento; ferramenta não oferecida, XML pela metade ou texto depois: é texto
        assert_eq!(lidas(interpretar_todas("<function=clima>\n<x>1</x>\n</function>", &f)), vec![("clima".into(), json!({}))]);
        assert!(chamadas_em_texto("<function=voar>\n<parameter=a>1</parameter>\n</function>", &f).is_empty());
        assert!(chamadas_em_texto("<function=clima>\n<parameter=cidade>Curitiba", &f).is_empty());
        assert!(chamadas_em_texto("<function=clima>\n</function>\nE mais um texto.", &f).is_empty());
        // segurar enquanto o começo pode ser o XML de uma ferramenta oferecida
        for comeco in ["<", "<fun", "<function=", "<function=cli", "<function=clima>\n<par"] {
            assert!(talvez_chamada_em_texto(comeco, &f), "{comeco:?}");
        }
        for comeco in ["<b>Oi", "<function=voar>", "<functional"] {
            assert!(!talvez_chamada_em_texto(comeco, &f), "{comeco:?}");
        }
    }

    #[test]
    fn llama_varias_chamadas_e_tipos_pelo_esquema() {
        let f = oferecidas();
        let a = r#"{"name": "somar", "parameters": {"a": 1, "b": 2}}"#;
        let b = r#"{"name": "clima", "parameters": {"cidade": "Natal"}}"#;
        let esperado = vec![somar(json!(1), json!(2)), ("clima".into(), json!({"cidade": "Natal"}))];
        assert_eq!(lidas(chamadas_em_texto(&format!("{a}; {b}"), &f)), esperado);
        assert_eq!(lidas(chamadas_em_texto(&format!("{a}\n{b}"), &f)), esperado);
        assert_eq!(lidas(chamadas_em_texto(&format!("[{a}, {b}]"), &f)), esperado);
        // modelo pequeno escreve número como texto, objeto como texto JSON e CEP como número
        let solto = r#"{"name": "clima", "parameters": {"cidade": "Natal", "dias": "3", "detalhe": "{\"chuva\": false}", "cep": 59000}}"#;
        assert_eq!(
            lidas(chamadas_em_texto(solto, &f)),
            vec![("clima".into(), json!({"cidade": "Natal", "dias": 3, "detalhe": {"chuva": false}, "cep": "59000"}))]
        );
        // texto que não é do tipo pedido fica como veio
        let ruim = r#"{"name": "clima", "parameters": {"cidade": "Natal", "dias": "três"}}"#;
        assert_eq!(lidas(chamadas_em_texto(ruim, &f)), vec![("clima".into(), json!({"cidade": "Natal", "dias": "três"}))]);
    }

    #[test]
    fn texto_comum_nunca_vira_chamada() {
        let f = oferecidas();
        for texto in [
            "",
            "   ",
            "{}",
            "[]",
            "Olá! Em que posso ajudar?",
            "Para configurar use {\"cidade\": \"Recife\"} no arquivo.",
            "A sintaxe é {a; b} e [c, d].",
            r#"{"cidade": "Recife"}"#,
            r#"{"name": "desconhecida", "parameters": {}}"#,
            r#"{"name": "clima", "temperatura": 25}"#,
            r#"{"name": "clima", "parameters": [1, 2]}"#,
            r#"{"name": "clima", "parameters": {"cidade": "Recife"}"#,
            r#"Aqui está: {"name": "clima", "parameters": {"cidade": "Recife"}}"#,
            r#"{"name": "clima", "parameters": {"cidade": "Recife"}} e depois eu explico."#,
            r#"{"name": "clima", "parameters": {}}; {"name": "nao_existe", "parameters": {}}"#,
            r#"clima[ARGS]{"cidade": "Recife"}"#,
            "call:clima{cidade:<|\"|>Recife<|\"|>}",
        ] {
            assert!(chamadas_em_texto(texto, &f).is_empty(), "virou chamada: {texto:?}");
        }
        // sem ferramentas oferecidas, nem a chamada perfeita conta
        assert!(chamadas_em_texto(r#"{"name": "clima", "parameters": {}}"#, &[]).is_empty());
    }

    #[test]
    fn deteccao_antecipada_da_chamada_em_texto() {
        let f = oferecidas();
        for segura in [
            "",
            "  \n",
            "{",
            "{\"",
            "{\"na",
            "{\"name\"",
            "{\"name\" ",
            "{\"name\": ",
            "{\"name\": \"cli",
            "{\"name\": \"clima\", \"parameters\": {",
            "{\"type\": \"function\"",
            "[",
            "[{\"name\": \"somar\"",
            "<|pyt",
            "<|python_tag|>{\"name\": \"somar\"",
            "`",
            "```",
            "```json\n",
            "```json\n{\"name\": \"somar\"",
        ] {
            assert!(talvez_chamada_em_texto(segura, &f), "devia segurar: {segura:?}");
        }
        for solta in [
            "O",
            "Olá",
            "1",
            "{\"ci",
            "{\"cidade\"",
            "{\"name\": \"xis",
            "{\"name\": \"climat",
            "{\"name\": \"climatologia\"",
            "{\"name\": 5",
            "[1, 2]",
            "```python\nprint",
            "Aqui: {\"name\": \"clima\"",
        ] {
            assert!(!talvez_chamada_em_texto(solta, &f), "devia soltar: {solta:?}");
        }
        assert!(!talvez_chamada_em_texto("{", &[]));
    }

    #[test]
    fn entrada_malformada_nao_quebra() {
        let f = oferecidas();
        let fundo_gemma = format!("call:f{{a:{}}}", "[".repeat(100_000));
        let fundo_json = "[".repeat(100_000);
        let fundo_obj = "{\"a\":".repeat(50_000);
        let casos = [
            "",
            "call:",
            "call:x",
            "call:x{",
            "call:x{a:",
            "call:x{a:<|\"|>sem fim",
            "call:x{a:[1,2",
            "<function=",
            "<function=x",
            "<function=x><parameter=",
            "<function=x><parameter=a>1",
            "<function=><function=>",
            "[ARGS]",
            "x[ARGS]",
            "x[ARGS]{",
            "x[ARGS]5abc",
            "ç[ARGS]{\"a\": \"ã\"}",
            "[TOOL_CALLS]",
            "[TOOL_CALLS][TOOL_CALLS]",
            "[CALL_ID][ARGS]{}",
            "{\"name\":",
            "[{\"name\": 1}]",
            "{\"name\": \"a\", \"arguments\": \"não é json\"}",
            "\u{FFFD}\u{0}{",
            fundo_gemma.as_str(),
            fundo_json.as_str(),
            fundo_obj.as_str(),
        ];
        for c in casos {
            let _ = interpretar_todas(c, &f);
            let _ = interpretar(c, &f);
            assert!(chamadas_em_texto(c, &f).is_empty(), "virou chamada: {c:?}");
            let _ = talvez_chamada_em_texto(c, &f);
        }
        assert!(interpretar_todas("[ARGS]", &f).is_empty());
        assert!(interpretar_todas("{\"name\": \"a\", \"arguments\": \"não é json\"}", &f).is_empty());
        assert!(interpretar_todas(&fundo_gemma, &f).is_empty());
        // o que deu para ler sai, com argumentos sempre objeto
        assert_eq!(lidas(interpretar_todas("<function=x><parameter=a>1", &f)), vec![("x".into(), json!({"a": 1}))]);
        assert_eq!(lidas(interpretar_todas("ç[ARGS]{\"a\": \"ã\"}", &f)), vec![("ç".into(), json!({"a": "ã"}))]);
    }
}
