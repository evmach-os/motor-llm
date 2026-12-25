//! O que cada provedor de voz aceita e responde: ElevenLabs, Google (Gemini TTS) e Azure (MAI-Voice). Conferido na
//! documentação oficial em dezembro de 2026 (os endereços estão em `docs/VOZ.md`).
//!
//! Todos entregam PCM de 24 kHz, 16 bits, mono, em fluxo: a ElevenLabs e a Azure mandam os bytes crus no corpo; o
//! Gemini, eventos SSE com base64.

use super::Emocao;
use crate::online::http::{ErroOnline, Requisicao, Sse};
use base64::Engine;
use serde_json::{Value, json};

pub const TAXA_HZ: u32 = 24_000;
pub const DATA_DA_TABELA: &str = "2026-12-22";

/// 01/01/2027 00:00 UTC: o preço do Gemini TTS dobra.
const VIRADA_2027_MS: u64 = 1_798_761_600_000;

pub struct ModeloOnline {
    pub id: &'static str,
    pub descricao: &'static str,
    /// interpreta a emoção pedida; `false` = ela é ignorada
    pub emocoes: bool,
}

pub struct VozPronta {
    pub id: &'static str,
    pub descricao: &'static str,
    /// os estilos que ela tem (Azure); vazio nos outros
    estilos: &'static [&'static str],
}

pub struct ProvedorVoz {
    pub id: &'static str,
    pub nome: &'static str,
    /// de quem é a chave: o Gemini usa a mesma da conversa (`google`)
    pub chave: &'static str,
    pub url_padrao: &'static str,
    pub site_chaves: &'static str,
    pub aviso: &'static str,
    /// o primeiro é o recomendado
    pub modelos: &'static [ModeloOnline],
    /// as vozes que se sabe existir, para escolher sem consultar o provedor
    pub vozes: &'static [VozPronta],
}

const fn voz(id: &'static str, descricao: &'static str) -> VozPronta {
    VozPronta { id, descricao, estilos: &[] }
}

const TODOS_OS_ESTILOS: &[&str] = &["angry", "fearful", "happy", "sad", "surprised", "whispering", "softvoice"];

pub const PROVEDORES: &[ProvedorVoz] = &[
    ProvedorVoz {
        id: "elevenlabs",
        nome: "ElevenLabs",
        chave: "elevenlabs",
        url_padrao: "https://api.elevenlabs.io",
        site_chaves: "https://elevenlabs.io/app/settings/api-keys",
        aviso: "Escolha na sua conta uma voz com sotaque brasileiro: o modelo segue o sotaque da voz. O histórico guarda o texto e o áudio na conta (só o plano empresarial desliga).",
        modelos: &[
            ModeloOnline { id: "eleven_v4", descricao: "Eleven v4 — o mais expressivo; segue a emoção pedida. US$ 0,08 por mil caracteres", emocoes: true },
            ModeloOnline { id: "eleven_v4_turbo", descricao: "Eleven v4 Turbo — responde mais rápido, com emoção. US$ 0,04 por mil caracteres", emocoes: true },
            ModeloOnline { id: "eleven_v3", descricao: "Eleven v3 — com emoção, interpretação mais forte. US$ 0,08 por mil caracteres", emocoes: true },
            ModeloOnline { id: "eleven_multilingual_v2", descricao: "Multilingual v2 — o mais constante; ignora a emoção. US$ 0,08 por mil caracteres", emocoes: false },
            ModeloOnline { id: "eleven_flash_v2_5", descricao: "Flash v2.5 — rápido; ignora a emoção. US$ 0,04 por mil caracteres", emocoes: false },
        ],
        vozes: &[],
    },
    ProvedorVoz {
        id: "gemini",
        nome: "Google (Gemini TTS)",
        chave: "google",
        url_padrao: "https://generativelanguage.googleapis.com/v1beta",
        site_chaves: "https://aistudio.google.com/apikey",
        aviso: "Usa a mesma chave do Google da conversa. No plano gratuito, o Google pode usar o texto para melhorar os produtos dele. O preço dobra em 01/01/2027.",
        modelos: &[
            ModeloOnline { id: "gemini-3.8-flash-tts", descricao: "Gemini 3.8 Flash TTS — segue a emoção pedida. Cerca de US$ 0,00225 por 10 s de fala (o dobro em 2027)", emocoes: true },
            ModeloOnline { id: "gemini-3.8-flash-lite-tts", descricao: "Gemini 3.8 Flash-Lite TTS — mais rápido e barato, com emoção. Cerca de US$ 0,0015 por 10 s de fala (o dobro em 2027)", emocoes: true },
        ],
        vozes: &[
            voz("Leda", "jovem"),
            voz("Aoede", "leve"),
            voz("Kore", "firme"),
            voz("Achernar", "suave"),
            voz("Vindemiatrix", "gentil"),
            voz("Sulafat", "calorosa"),
            voz("Callirrhoe", "tranquila"),
            voz("Despina", "macia"),
            voz("Erinome", "clara"),
            voz("Autonoe", "brilhante"),
            voz("Laomedeia", "animada"),
            voz("Pulcherrima", "direta"),
            voz("Zephyr", "brilhante"),
            voz("Gacrux", "madura"),
            voz("Puck", "animada"),
            voz("Charon", "informativa"),
            voz("Fenrir", "empolgada"),
            voz("Orus", "firme"),
            voz("Enceladus", "soprosa"),
            voz("Iapetus", "clara"),
            voz("Umbriel", "tranquila"),
            voz("Algieba", "macia"),
            voz("Algenib", "rouca"),
            voz("Rasalgethi", "informativa"),
            voz("Alnilam", "firme"),
            voz("Schedar", "uniforme"),
            voz("Achird", "amigável"),
            voz("Zubenelgenubi", "casual"),
            voz("Sadachbia", "viva"),
            voz("Sadaltager", "sábia"),
        ],
    },
    ProvedorVoz {
        id: "azure",
        nome: "Azure (MAI-Voice)",
        chave: "azure",
        url_padrao: "https://eastus.tts.speech.microsoft.com",
        site_chaves: "https://portal.azure.com",
        aviso: "A URL base leva a região do seu recurso de Fala (ex.: https://eastus.tts.speech.microsoft.com); o MAI-Voice não é servido no Brasil. Está em prévia pública. A intensidade não muda nada aqui.",
        modelos: &[
            ModeloOnline { id: "MAI-Voice-2.1-Flash", descricao: "MAI-Voice 2.1 Flash — feito para resposta rápida, com emoção. Preço: veja na Azure", emocoes: true },
            ModeloOnline { id: "MAI-Voice-2.1", descricao: "MAI-Voice 2.1 — o de maior qualidade, com emoção. Preço: veja na Azure", emocoes: true },
        ],
        vozes: &[
            VozPronta { id: "pt-BR-Luana", descricao: "feminina, brasileira; todas as emoções", estilos: TODOS_OS_ESTILOS },
            VozPronta { id: "pt-BR-Caio", descricao: "masculina, brasileira; todas as emoções", estilos: TODOS_OS_ESTILOS },
            VozPronta { id: "pt-BR-Rafael", descricao: "masculina, brasileira; sem medo nem sussurro", estilos: &["angry", "happy", "sad", "surprised", "softvoice"] },
            VozPronta { id: "pt-BR-Pedro", descricao: "masculina, brasileira; sem raiva, medo nem sussurro", estilos: &["happy", "sad", "surprised", "softvoice"] },
            VozPronta { id: "pt-BR-Harper", descricao: "feminina, brasileira; só narração neutra", estilos: &["neutral"] },
            VozPronta { id: "pt-BR-Grant", descricao: "masculina, brasileira; só neutra", estilos: &["neutral"] },
        ],
    },
];

pub fn provedor(id: &str) -> Option<&'static ProvedorVoz> {
    PROVEDORES.iter().find(|p| p.id == id)
}

/// `provedor:modelo` de voz → os dois. Um modelo fora da tabela passa (o provedor lança outros), mas sem emoção.
pub fn separar(nome: &str) -> Option<(&'static ProvedorVoz, &str)> {
    let (p, m) = nome.split_once(':')?;
    let valido = !m.is_empty() && m.len() <= 100 && m.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b));
    provedor(p).filter(|_| valido).map(|p| (p, m))
}

impl ProvedorVoz {
    pub fn emocoes(&self, modelo: &str) -> bool {
        self.modelos.iter().any(|m| m.id == modelo && m.emocoes)
    }
}

/// Um id de voz do provedor: vai para a URL ou para o SSML, então só o que os três usam.
pub fn id_de_voz_valido(id: &str) -> bool {
    !id.is_empty() && id.len() <= 200 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

/// O que se quer falar, já conferido.
pub struct FalaOnline<'a> {
    pub texto: &'a str,
    /// a voz, no provedor
    pub voz: &'a str,
    pub idioma: &'a str,
    pub emocao: Emocao,
    pub intensidade: f32,
    /// a mesma em toda fala da voz: é o que a mantém parecida de uma vez para a outra
    pub semente: u32,
}

/// Como ler o corpo da resposta.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Leitura {
    Pcm,
    SseBase64,
}

pub struct PedidoOnline {
    pub req: Requisicao,
    pub tipo: &'static str,
    pub leitura: Leitura,
}

pub fn cabecalhos(p: &ProvedorVoz, chave: &str) -> Vec<(String, String)> {
    let nome = match p.id {
        "elevenlabs" => "xi-api-key",
        "gemini" => "x-goog-api-key",
        _ => "ocp-apim-subscription-key",
    };
    vec![(nome.into(), chave.into())]
}

/// Pouco, normal ou muito, para os provedores que só entendem palavras.
fn grau(intensidade: f32) -> &'static str {
    match intensidade {
        i if i < 0.34 => "slightly ",
        i if i < 0.75 => "",
        _ => "very ",
    }
}

fn estilo_gemini(f: &FalaOnline) -> String {
    let sotaque = match f.idioma {
        "pt-BR" => "native Brazilian Portuguese accent, ".to_string(),
        i => format!("native {i} accent, "),
    };
    let g = grau(f.intensidade);
    let jeito = match f.emocao {
        Emocao::Neutra => "calm, natural everyday conversation".to_string(),
        Emocao::Alegre => format!("{g}happy, natural"),
        Emocao::Sussurro => format!("{g}soft whisper, close to the listener"),
        Emocao::Raiva => format!("{g}angry, believable, not theatrical"),
        Emocao::Medo => format!("{g}afraid, tense, believable"),
        Emocao::Triste => format!("{g}sad, subdued"),
        Emocao::Surpresa => format!("{g}surprised, natural"),
    };
    format!("{sotaque}{jeito}")
}

/// A marca de interpretação da ElevenLabs (v3 e v4): entre colchetes, antes do texto.
fn marca_elevenlabs(f: &FalaOnline) -> String {
    let palavra = match f.emocao {
        Emocao::Neutra => return String::new(),
        Emocao::Sussurro => return "[whispers] ".into(),
        Emocao::Alegre => "happy",
        Emocao::Raiva => "angry",
        Emocao::Medo => "scared",
        Emocao::Triste => "sad",
        Emocao::Surpresa => "surprised",
    };
    format!("[{}{palavra}] ", grau(f.intensidade))
}

/// O estilo da Azure, só entre os que a voz tem. Uma voz fora da tabela recebe o pedido como está.
fn estilo_azure(f: &FalaOnline) -> Option<&'static str> {
    let querido: &[&'static str] = match f.emocao {
        Emocao::Neutra => return None,
        Emocao::Alegre => &["happy"],
        Emocao::Sussurro => &["whispering", "softvoice"],
        Emocao::Raiva => &["angry"],
        Emocao::Medo => &["fearful"],
        Emocao::Triste => &["sad"],
        Emocao::Surpresa => &["surprised"],
    };
    match provedor("azure").and_then(|p| p.vozes.iter().find(|v| v.id == f.voz)) {
        Some(v) => querido.iter().find(|e| v.estilos.contains(e)).copied(),
        None => querido.first().copied(),
    }
}

fn xml(t: &str) -> String {
    t.chars()
        // o XML 1.0 não aceita controles, nem escapados
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .fold(String::with_capacity(t.len()), |mut s, c| {
            match c {
                '&' => s.push_str("&amp;"),
                '<' => s.push_str("&lt;"),
                '>' => s.push_str("&gt;"),
                '"' => s.push_str("&quot;"),
                '\'' => s.push_str("&apos;"),
                c => s.push(c),
            }
            s
        })
}

/// O serviço da Azure mora em dois tipos de endereço: o da região e o do recurso (com `/tts` na frente).
fn base_azure(base: &str) -> String {
    if base.contains(".cognitiveservices.azure.") { format!("{base}/tts/cognitiveservices") } else { format!("{base}/cognitiveservices") }
}

pub fn pedido(p: &ProvedorVoz, base: &str, modelo: &str, chave: &str, f: &FalaOnline) -> PedidoOnline {
    let mut cab = cabecalhos(p, chave);
    match p.id {
        "elevenlabs" => {
            let expressivo = p.emocoes(modelo);
            let texto = if expressivo { format!("{}{}", marca_elevenlabs(f), f.texto) } else { f.texto.to_string() };
            // os ajustes são sempre os mesmos: mudar a estabilidade entre uma fala e outra muda a voz
            let mut corpo = json!({ "text": texto, "model_id": modelo, "seed": f.semente, "voice_settings": { "stability": 0.5, "similarity_boost": 0.75 } });
            if modelo != "eleven_multilingual_v2" {
                corpo["language_code"] = json!(f.idioma.split('-').next().unwrap_or_default());
            }
            PedidoOnline {
                req: Requisicao { url: format!("{base}/v1/text-to-speech/{}/stream?output_format=pcm_24000", f.voz), cabecalhos: cab, corpo: corpo.to_string() },
                tipo: "application/json",
                leitura: Leitura::Pcm,
            }
        }
        "gemini" => {
            let corpo = json!({
                "model": modelo,
                "input": [{ "type": "user_input", "content": [{
                    "type": "text", "text": f.texto, "annotations": [{ "type": "speech_metadata", "style": estilo_gemini(f) }],
                }] }],
                "response_format": { "type": "audio", "mime_type": "audio/l16", "sample_rate": TAXA_HZ },
                "generation_config": { "speech_config": [{ "voice": f.voz }] },
                // o Google não precisa guardar a fala para depois
                "store": false,
                "stream": true,
            });
            PedidoOnline {
                req: Requisicao { url: format!("{base}/interactions"), cabecalhos: cab, corpo: corpo.to_string() },
                tipo: "application/json",
                leitura: Leitura::SseBase64,
            }
        }
        _ => {
            cab.push(("x-microsoft-outputformat".into(), "raw-24khz-16bit-mono-pcm".into()));
            let texto = xml(f.texto);
            let dentro = match estilo_azure(f) {
                Some(e) => format!(r#"<mstts:express-as style="{e}">{texto}</mstts:express-as>"#),
                None => texto,
            };
            let ssml = format!(
                r#"<speak version="1.0" xmlns="http://www.w3.org/2001/10/synthesis" xmlns:mstts="http://www.w3.org/2001/mstts" xml:lang="{}"><voice name="{}:{modelo}">{dentro}</voice></speak>"#,
                xml(f.idioma),
                f.voz,
            );
            PedidoOnline {
                req: Requisicao { url: format!("{}/v1", base_azure(base)), cabecalhos: cab, corpo: ssml },
                tipo: "application/ssml+xml",
                leitura: Leitura::Pcm,
            }
        }
    }
}

/// O que se tirou de um evento do Gemini.
#[derive(Default, Debug)]
pub struct Evento {
    pub pcm: Vec<u8>,
    pub fim: bool,
    pub tokens: Option<(u32, u32)>,
    pub id: Option<String>,
}

/// Lê uma linha do fluxo do Gemini.
pub fn ler_linha(sse: &mut Sse, linha: Option<&str>) -> Result<Evento, ErroOnline> {
    let ev = match linha {
        Some(l) => sse.empurrar(l),
        None => sse.soltar(),
    };
    let Some((_, dado)) = ev else { return Ok(Evento::default()) };
    let Ok(v) = serde_json::from_str::<Value>(&dado) else { return Ok(Evento::default()) }; // "[DONE]"
    let mut e = Evento::default();
    let falhou = |m: &str| ErroOnline::novo(0, "provedor", format!("erro no meio da fala: {m}"));
    match v["event_type"].as_str().unwrap_or_default() {
        "step.delta" if v["delta"]["type"] == "audio" => {
            e.pcm = base64::engine::general_purpose::STANDARD
                .decode(v["delta"]["data"].as_str().unwrap_or_default())
                .map_err(|_| falhou("áudio que não é base64"))?;
        }
        "interaction.created" => e.id = v["interaction"]["id"].as_str().filter(|s| !s.is_empty()).map(String::from),
        "interaction.completed" => {
            let i = &v["interaction"];
            if let Some(s) = i["status"].as_str().filter(|s| *s != "completed") {
                return Err(falhou(&format!("terminou como \"{s}\"")));
            }
            let n = |c: &str| i["usage"][c].as_u64().map(|n| n as u32);
            e.tokens = n("total_input_tokens").zip(n("total_output_tokens"));
            e.fim = true;
        }
        "error" => return Err(falhou(v["error"]["message"].as_str().unwrap_or("sem explicação"))),
        _ => {}
    }
    Ok(e)
}

/// O custo pela tabela publicada (US$). `None` = o provedor não publica um preço que dê para calcular.
pub fn custo(p: &ProvedorVoz, modelo: &str, caracteres: usize, tokens: Option<(u32, u32)>, agora_ms: u64) -> Option<f64> {
    match p.id {
        "elevenlabs" => {
            let por_mil = match modelo {
                "eleven_v4" | "eleven_v3" | "eleven_multilingual_v2" => 0.08,
                "eleven_v4_turbo" | "eleven_flash_v2_5" => 0.04,
                _ => return None,
            };
            Some(caracteres as f64 / 1000.0 * por_mil)
        }
        "gemini" => {
            let (entrada, saida) = tokens?;
            let dobro = if agora_ms >= VIRADA_2027_MS { 2.0 } else { 1.0 };
            let (pe, ps) = match modelo {
                "gemini-3.8-flash-tts" => (0.5, 9.0),
                "gemini-3.8-flash-lite-tts" => (0.5, 6.0),
                _ => return None,
            };
            Some((f64::from(entrada) * pe + f64::from(saida) * ps) * dobro / 1e6)
        }
        _ => None,
    }
}

/// Uma voz que o provedor oferece para a chave.
#[derive(Clone, Debug, serde::Serialize, PartialEq)]
pub struct VozListada {
    pub id: String,
    pub nome: String,
    pub descricao: String,
}

/// A consulta das vozes. Também serve para conferir a chave: não gera nada, então não custa nada.
pub fn url_das_vozes(p: &ProvedorVoz, base: &str, idioma: &str) -> String {
    match p.id {
        "elevenlabs" => format!("{base}/v2/voices?page_size=100"),
        "gemini" => format!("{base}/voices?page_size=1000&language_code={idioma}"),
        _ => format!("{}/voices/list", base_azure(base)),
    }
}

pub fn ler_vozes(p: &ProvedorVoz, v: &Value, idioma: &str) -> Vec<VozListada> {
    let t = |x: &Value| x.as_str().unwrap_or_default().to_string();
    let junta = |partes: Vec<String>| partes.into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
    let vazio = Vec::new();
    let mut l: Vec<VozListada> = match p.id {
        "elevenlabs" => v["voices"]
            .as_array()
            .unwrap_or(&vazio)
            .iter()
            .map(|x| {
                let r = &x["labels"];
                VozListada { id: t(&x["voice_id"]), nome: t(&x["name"]), descricao: junta(vec![t(&r["language"]), t(&r["accent"]), t(&r["gender"]), t(&r["age"]), t(&x["category"])]) }
            })
            .collect(),
        "gemini" => v["voices"]
            .as_array()
            .unwrap_or(&vazio)
            .iter()
            .map(|x| VozListada { id: t(&x["id"]), nome: t(&x["display_name"]), descricao: junta(vec![t(&x["accent"]), t(&x["gender"]), t(&x["description"])]) })
            .collect(),
        // cada voz aparece uma vez por modelo ("pt-BR-Luana:MAI-Voice-2.1"): o modelo se escolhe à parte
        _ => v
            .as_array()
            .unwrap_or(&vazio)
            .iter()
            .filter(|x| x["Locale"].as_str().is_some_and(|l| l.eq_ignore_ascii_case(idioma)))
            .filter_map(|x| {
                let (id, _) = x["ShortName"].as_str()?.split_once(":MAI-Voice")?;
                Some(VozListada { id: id.into(), nome: id.into(), descricao: junta(vec![t(&x["Gender"]), t(&x["LocaleName"])]) })
            })
            .collect(),
    };
    l.retain(|x| id_de_voz_valido(&x.id));
    let mut vistos = std::collections::HashSet::new();
    l.retain(|x| vistos.insert(x.id.clone()));
    l
}
