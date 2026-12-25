//! O template de chat do modelo (`chat_template.jinja`, o mesmo arquivo que o transformers usa), compilado
//! UMA vez por modelo carregado. Recebe a conversa no formato do Hugging Face (JSON):
//!
//! ```json
//! [{"role": "system", "content": "…"},
//!  {"role": "user", "content": [{"type": "text", "text": "…"}, {"type": "image"}]},
//!  {"role": "assistant", "content": "…", "reasoning": "…", "tool_calls": [{"id": "…", "function": {"name": "…", "arguments": {…}}}]},
//!  {"role": "tool", "tool_call_id": "…", "name": "…", "content": "…"}]
//! ```
//!
//! e as ferramentas no formato de função do Hugging Face (`{"type": "function", "function": {name, description, parameters}}`).

use anyhow::{Context, Result};
use std::path::Path;

pub struct Template {
    env: minijinja::Environment<'static>,
    bos: String,
    eos: String,
}

fn ler_json(p: &Path) -> Option<serde_json::Value> {
    std::fs::read_to_string(p).ok().and_then(|s| serde_json::from_str(&s).ok())
}

/// Data de hoje no formato do `strftime_now("%d %b %Y")` dos templates (ex.: "19 Dec 2026").
/// A data de hoje (UTC): (ano, mês, dia).
fn hoje() -> (i64, i64, i64) {
    let dias = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() / 86_400).unwrap_or(0) as i64;
    data_civil(dias)
}

/// Dias desde 1970-01-01 → (ano, mês, dia) — civil_from_days (Howard Hinnant).
fn data_civil(dias: i64) -> (i64, i64, i64) {
    let z = dias + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// O `strftime_now(formato)` dos templates do transformers, para as datas: `%Y %y %m %d %b %B %%` (o Llama 3
/// pede `%d %b %Y`; o Ministral 3, `%Y-%m-%d` e recorta o ano e o mês). Hora não há: fica `00`.
fn strftime((a, m, d): (i64, i64, i64), formato: &str) -> String {
    const MESES: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let mes = MESES[(m - 1).clamp(0, 11) as usize];
    let mut saida = String::new();
    let mut it = formato.chars();
    while let Some(c) = it.next() {
        if c != '%' {
            saida.push(c);
            continue;
        }
        match it.next() {
            Some('Y') => saida.push_str(&a.to_string()),
            Some('y') => saida.push_str(&format!("{:02}", a % 100)),
            Some('m') => saida.push_str(&format!("{m:02}")),
            Some('d') => saida.push_str(&format!("{d:02}")),
            Some('b') => saida.push_str(&mes[..3]),
            Some('B') => saida.push_str(mes),
            Some('H' | 'M' | 'S') => saida.push_str("00"),
            Some('%') => saida.push('%'),
            Some(outro) => {
                saida.push('%');
                saida.push(outro);
            }
            None => saida.push('%'),
        }
    }
    saida
}

/// Como o `json.dumps` escreve.
struct Json {
    ensure_ascii: bool,
    indent: Option<String>,
    item: String,
    chave: String,
    ordenar: bool,
}

fn tojson_python(v: minijinja::Value, indent_posicional: Option<minijinja::Value>, kw: minijinja::value::Kwargs) -> Result<minijinja::Value, minijinja::Error> {
    let erro = |m: String| minijinja::Error::new(minijinja::ErrorKind::InvalidOperation, m);
    let ensure_ascii: Option<bool> = kw.get("ensure_ascii")?;
    let indent: Option<minijinja::Value> = kw.get::<Option<minijinja::Value>>("indent")?.or(indent_posicional);
    let separadores: Option<minijinja::Value> = kw.get("separators")?;
    let ordenar: Option<bool> = kw.get("sort_keys")?;
    kw.assert_all_used()?;
    let indent = match indent {
        None => None,
        Some(i) if i.is_none() || i.is_undefined() => None,
        Some(i) => match i.as_i64() {
            Some(n) => Some(" ".repeat(n.clamp(0, 32) as usize)),
            None => Some(i.as_str().map(String::from).ok_or_else(|| erro("tojson: indent deve ser número ou texto".into()))?),
        },
    };
    let (item, chave) = match separadores {
        Some(sep) if !sep.is_none() && !sep.is_undefined() => {
            let partes: Vec<String> = sep.try_iter()?.filter_map(|x| x.as_str().map(String::from)).collect();
            match &partes[..] {
                [a, b] => (a.clone(), b.clone()),
                _ => return Err(erro("tojson: separators deve ter dois textos".into())),
            }
        }
        _ => (if indent.is_some() { "," } else { ", " }.to_string(), ": ".to_string()),
    };
    let j: serde_json::Value = serde_json::to_value(&v).map_err(|e| erro(format!("tojson: {e}")))?;
    let cfg = Json { ensure_ascii: ensure_ascii.unwrap_or(false), indent, item, chave, ordenar: ordenar.unwrap_or(false) };
    let mut out = String::new();
    escrever_json(&j, &mut out, 0, &cfg);
    Ok(minijinja::Value::from_safe_string(out))
}

fn quebra(out: &mut String, nivel: usize, cfg: &Json) {
    if let Some(ind) = &cfg.indent {
        out.push('\n');
        for _ in 0..nivel {
            out.push_str(ind);
        }
    }
}

fn escrever_json(v: &serde_json::Value, out: &mut String, nivel: usize, cfg: &Json) {
    use serde_json::Value as V;
    match v {
        V::Null => out.push_str("null"),
        V::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        V::Number(n) => out.push_str(&n.to_string()),
        V::String(t) => escrever_texto_json(t, out, cfg.ensure_ascii),
        V::Array(a) if a.is_empty() => out.push_str("[]"),
        V::Array(a) => {
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push_str(&cfg.item);
                }
                quebra(out, nivel + 1, cfg);
                escrever_json(x, out, nivel + 1, cfg);
            }
            quebra(out, nivel, cfg);
            out.push(']');
        }
        V::Object(m) if m.is_empty() => out.push_str("{}"),
        V::Object(m) => {
            let mut chaves: Vec<&String> = m.keys().collect();
            if cfg.ordenar {
                chaves.sort();
            }
            out.push('{');
            for (i, k) in chaves.into_iter().enumerate() {
                if i > 0 {
                    out.push_str(&cfg.item);
                }
                quebra(out, nivel + 1, cfg);
                escrever_texto_json(k, out, cfg.ensure_ascii);
                out.push_str(&cfg.chave);
                escrever_json(&m[k], out, nivel + 1, cfg);
            }
            quebra(out, nivel, cfg);
            out.push('}');
        }
    }
}

/// As regras de escape do `json.dumps`.
fn escrever_texto_json(t: &str, out: &mut String, ensure_ascii: bool) {
    out.push('"');
    for c in t.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c if ensure_ascii && !c.is_ascii() => {
                let mut buf = [0u16; 2];
                for u in c.encode_utf16(&mut buf) {
                    out.push_str(&format!("\\u{u:04x}"));
                }
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Templates embutidos para modelos conhecidos que o repositório publica SEM template de chat: valem quando a pasta
/// não traz nem `chat_template.jinja` nem `chat_template` no `tokenizer_config.json` (um download feito em outra
/// máquina, pela tela, também carrega).
/// - Manacá 1B Instruct (LNCC): o Alpaca-PT do treino (`docs/serving/alpacapt.jinja` do GitHub oficial) + o bos.
fn embutido(pasta: &Path) -> Option<&'static str> {
    let nome = pasta.file_name()?.to_string_lossy().to_lowercase();
    if nome.starts_with("manaca") && nome.contains("instruct") {
        return Some(include_str!("templates/manaca-alpaca-pt.jinja"));
    }
    None
}

impl Template {
    pub fn carregar(pasta: &Path) -> Result<Self> {
        let tk = ler_json(&pasta.join("tokenizer_config.json")).unwrap_or_default();
        // o `chat_template.jinja` ou, nos repositórios de antes dele (Qwen3 oficial, transformers 4.5x), o
        // `chat_template` do `tokenizer_config.json` — texto ou lista de templates com nome (o `default`)
        let fonte = match std::fs::read_to_string(pasta.join("chat_template.jinja")) {
            Ok(f) => f,
            Err(_) => match &tk["chat_template"] {
                serde_json::Value::String(s) => s.clone(),
                serde_json::Value::Array(a) => a
                    .iter()
                    .find(|t| t["name"] == "default")
                    .and_then(|t| t["template"].as_str())
                    .map(String::from)
                    .context("o tokenizer_config.json traz templates de chat, mas nenhum 'default'")?,
                _ => match embutido(pasta) {
                    Some(t) => t.to_string(),
                    None => anyhow::bail!(
                        "o modelo não traz template de chat (nem chat_template.jinja nem chat_template no tokenizer_config.json): \
                         o motor não sabe montar a conversa no formato dele"
                    ),
                },
            },
        };
        // `{% generation %}…{% endgeneration %}` é extensão do transformers (marca a fala do assistente para
        // o treino); na inferência não muda o texto. Vira um `if true`, que mantém o controle de espaço (`-`),
        // de um lado, do outro ou dos dois (o Tucano 3 usa `{%- generation %}`).
        let mut fonte = fonte;
        for (abre, fecha) in [("{%-", "-%}"), ("{%-", "%}"), ("{%", "-%}"), ("{%", "%}")] {
            fonte = fonte
                .replace(&format!("{abre} generation {fecha}"), &format!("{abre} if true {fecha}"))
                .replace(&format!("{abre} endgeneration {fecha}"), &format!("{abre} endif {fecha}"));
        }
        let especial = |nome: &str| -> String {
            match &tk[nome] {
                serde_json::Value::String(s) => s.clone(),
                serde_json::Value::Object(o) => o.get("content").and_then(|c| c.as_str()).unwrap_or_default().to_string(),
                _ => String::new(),
            }
        };
        let mut env = minijinja::Environment::new();
        // como o ambiente do transformers (`ImmutableSandboxedEnvironment(trim_blocks=True, lstrip_blocks=True)`):
        // sem isso, o template do Granite 4.2 saía com quebras de linha a mais
        env.set_trim_blocks(true);
        env.set_lstrip_blocks(true);
        // os templates do Hugging Face são Jinja do Python: `.get`, `.startswith`, `.strip`…
        env.set_unknown_method_callback(minijinja_contrib::pycompat::unknown_method_callback);
        env.add_function("raise_exception", |msg: String| -> Result<String, minijinja::Error> {
            Err(minijinja::Error::new(minijinja::ErrorKind::InvalidOperation, msg))
        });
        env.add_function("strftime_now", |formato: String| strftime(hoje(), &formato));
        // `tojson` como o do transformers (`json.dumps` do Python): separadores ", " e ": ", acentos sem escapar,
        // sem o escape de HTML do minijinja, e os argumentos `ensure_ascii`, `indent`, `separators` e `sort_keys`.
        // O do minijinja compactava e recusava `ensure_ascii` (o template do Granite 4.2 quebrava), e a lista de
        // ferramentas chegava ao modelo num formato diferente do que ele viu no treino.
        env.add_filter("tojson", tojson_python);
        // `x is iterable` como no Python: `none` NÃO é iterável. No minijinja é, e templates que fazem
        // `tools is iterable and tools | length > 0` (Granite 4.2) quebravam com `tools` = none.
        env.add_test("iterable", |v: minijinja::Value| !v.is_none() && !v.is_undefined() && v.try_iter().is_ok());
        env.add_template_owned("chat", fonte)?;
        Ok(Self { env, bos: especial("bos_token"), eos: especial("eos_token") })
    }

    /// Renderiza a conversa. `pensar` liga o raciocínio (`enable_thinking`); `gerar` acrescenta o começo da
    /// fala do assistente (`add_generation_prompt`).
    pub fn render(&self, mensagens: &serde_json::Value, ferramentas: Option<&serde_json::Value>, pensar: bool, gerar: bool) -> Result<String> {
        let ferramentas = ferramentas.filter(|f| f.as_array().is_some_and(|a| !a.is_empty()));
        Ok(self.env.get_template("chat")?.render(minijinja::context! {
            messages => minijinja::Value::from_serialize(mensagens),
            tools => ferramentas.map(minijinja::Value::from_serialize),
            enable_thinking => pensar,
            add_generation_prompt => gerar,
            bos_token => self.bos.as_str(),
            eos_token => self.eos.as_str(),
        })?)
    }
}

#[cfg(test)]
mod testes {
    fn renderizar(fonte: &str) -> String {
        let pasta = std::env::temp_dir().join(format!("motor-llm-tojson-{}-{}", std::process::id(), fonte.len()));
        std::fs::create_dir_all(&pasta).unwrap();
        std::fs::write(pasta.join("chat_template.jinja"), fonte).unwrap();
        let t = super::Template::carregar(&pasta).unwrap();
        let msgs = serde_json::json!([{ "role": "user", "content": "Açaí <b> \"x\"\n", "z": 1, "a": [1, 2.5, true, null] }]);
        let r = t.render(&msgs, None, false, false).unwrap();
        let _ = std::fs::remove_dir_all(&pasta);
        r
    }

    #[test]
    fn tojson_como_o_python() {
        // json.dumps(x, ensure_ascii=False): separadores ", " e ": ", ordem original, sem escape de HTML
        assert_eq!(renderizar("{{ messages[0] | tojson }}"), r#"{"role": "user", "content": "Açaí <b> \"x\"\n", "z": 1, "a": [1, 2.5, true, null]}"#);
        assert_eq!(renderizar("{{ messages[0].content | tojson(ensure_ascii=True) }}"), r#""A\u00e7a\u00ed <b> \"x\"\n""#);
        assert_eq!(renderizar("{{ messages[0].a | tojson(indent=2) }}"), "[\n  1,\n  2.5,\n  true,\n  null\n]");
        assert_eq!(renderizar("{{ messages[0] | tojson(sort_keys=true, separators=(',', ':')) }}"), r#"{"a":[1,2.5,true,null],"content":"Açaí <b> \"x\"\n","role":"user","z":1}"#);
    }

    #[test]
    fn datas_no_formato_pedido() {
        assert_eq!(super::data_civil(20_807), (2026, 12, 20));
        let dia = (2026, 3, 7);
        assert_eq!(super::strftime(dia, "%d %b %Y"), "07 Mar 2026");
        assert_eq!(super::strftime(dia, "%Y-%m-%d"), "2026-03-07");
        assert_eq!(super::strftime(dia, "%B de %y, 100%%"), "March de 26, 100%");
    }

    #[test]
    fn none_nao_e_iteravel_como_no_python() {
        let pasta = std::env::temp_dir().join(format!("motor-llm-template-{}", std::process::id()));
        std::fs::create_dir_all(&pasta).unwrap();
        // o trecho do Granite 4.2 que quebrava com `tools` = none
        let fonte = "{%- if tools is iterable and tools | length > 0 %}com{% else %}sem{% endif %}|{{ messages | length }}";
        std::fs::write(pasta.join("chat_template.jinja"), fonte).unwrap();
        let t = super::Template::carregar(&pasta).unwrap();
        let msgs = serde_json::json!([{ "role": "user", "content": "oi" }]);
        assert_eq!(t.render(&msgs, None, false, false).unwrap(), "sem|1");
        let ferramentas = serde_json::json!([{ "type": "function", "function": { "name": "f" } }]);
        assert_eq!(t.render(&msgs, Some(&ferramentas), false, false).unwrap(), "com|1");
        let _ = std::fs::remove_dir_all(&pasta);
    }

    #[test]
    fn generation_com_qualquer_controle_de_espaco() {
        // o Tucano 3 usa `{%- generation %}`; o Qwen3.5, `{%- generation -%}`
        assert_eq!(renderizar("a\n  {%- generation %}\nb{%- endgeneration %}  c"), "ab  c"); // o trim_blocks come a quebra
        assert_eq!(renderizar("a {% generation -%}  b {%- endgeneration -%}  c"), "a bc");
    }

    #[test]
    fn manaca_sem_template_usa_o_embutido() {
        let pasta = std::env::temp_dir().join(format!("motor-teste-{}", std::process::id())).join("manaca-1b-instruct");
        std::fs::create_dir_all(&pasta).unwrap();
        std::fs::write(pasta.join("tokenizer_config.json"), r#"{"bos_token": "<s>", "eos_token": "</s>"}"#).unwrap();
        let t = super::Template::carregar(&pasta).expect("o template embutido do Manacá");
        let m = serde_json::json!([{"role": "system", "content": "Seja breve."}, {"role": "user", "content": "Oi"}]);
        let texto = t.render(&m, None, false, true).unwrap();
        assert!(texto.starts_with("<s>Abaixo está uma instrução"), "{texto:?}");
        assert!(texto.ends_with("### Instrução:\nSeja breve.\n\nOi\n\n### Resposta:\n"), "{texto:?}");
        let _ = std::fs::remove_dir_all(pasta.parent().unwrap());
        // outro modelo sem template continua recusado, com a explicação
        let outro = std::env::temp_dir().join(format!("motor-teste-b-{}", std::process::id())).join("sem-template");
        std::fs::create_dir_all(&outro).unwrap();
        std::fs::write(outro.join("tokenizer_config.json"), "{}").unwrap();
        assert!(super::Template::carregar(&outro).is_err());
        let _ = std::fs::remove_dir_all(outro.parent().unwrap());
    }

    #[test]
    fn template_do_tokenizer_config_quando_nao_ha_jinja() {
        let pasta = std::env::temp_dir().join(format!("motor-llm-template-tk-{}", std::process::id()));
        std::fs::create_dir_all(&pasta).unwrap();
        let msgs = serde_json::json!([{ "role": "user", "content": "oi" }]);
        // Qwen3 oficial: o template mora no `tokenizer_config.json`
        std::fs::write(pasta.join("tokenizer_config.json"), r#"{"bos_token": "<s>", "chat_template": "{{ bos_token }}{{ messages[0].content }}"}"#).unwrap();
        assert_eq!(super::Template::carregar(&pasta).unwrap().render(&msgs, None, false, false).unwrap(), "<s>oi");
        // lista de templates com nome: o `default`
        std::fs::write(pasta.join("tokenizer_config.json"), r#"{"chat_template": [{"name": "tool_use", "template": "x"}, {"name": "default", "template": "d{{ messages | length }}"}]}"#).unwrap();
        assert_eq!(super::Template::carregar(&pasta).unwrap().render(&msgs, None, false, false).unwrap(), "d1");
        // sem template nenhum: o erro diz o porquê
        std::fs::write(pasta.join("tokenizer_config.json"), "{}").unwrap();
        assert!(super::Template::carregar(&pasta).err().unwrap().to_string().contains("não traz template de chat"));
        let _ = std::fs::remove_dir_all(&pasta);
    }
}
