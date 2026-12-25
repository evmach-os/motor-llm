//! Os provedores 3D por API: o que cada um faz, quanto cobra e como se fala com ele. Fontes e datas em `docs/3D.md`; os
//! formatos vêm das documentações e **não foram conferidos com chamada real**.
//!
//! Cada um traduz as mesmas quatro ações: criar, consultar, cancelar e ver o saldo.

use super::{Custo, Entrada, Pedido3d, Tipo};
use serde_json::{Value, json};

#[derive(Debug)]
pub struct Provedor3d {
    pub id: &'static str,
    pub nome: &'static str,
    pub url_padrao: &'static str,
    pub site_chaves: &'static str,
    /// a primeira é a padrão
    pub modelos: &'static [Modelo3d],
    /// o que a pessoa precisa saber antes de usar (termos, cancelamento)
    pub aviso: &'static str,
    pub prompt_max: usize,
}

#[derive(Debug)]
pub struct Modelo3d {
    pub id: &'static str,
    pub descricao: &'static str,
    pub texto: bool,
    pub imagem: bool,
    pub textura: bool,
}

pub const DATA_DA_TABELA: &str = "21/12/2026";

pub const PROVEDORES: &[Provedor3d] = &[
    Provedor3d {
        id: "tripo",
        nome: "Tripo",
        url_padrao: "https://openapi.tripo3d.ai/v3",
        site_chaves: "https://developers.tripo3d.ai/en/keys",
        modelos: &[
            Modelo3d {
                id: "v3.5-20261108",
                descricao: "H3.5 — o recomendado pela Tripo; textura PBR",
                texto: true,
                imagem: true,
                textura: true,
            },
            Modelo3d { id: "v3.1-20260211", descricao: "H3.1 — mais barato", texto: true, imagem: true, textura: false },
        ],
        aviso: "Pré-paga em dólar. Não há como cancelar uma tarefa já enviada: ela termina e é cobrada. Com conta paga, a saída é sua e pode ser usada comercialmente; com crédito grátis, não.",
        prompt_max: 1024,
    },
    Provedor3d {
        id: "meshy",
        nome: "Meshy",
        url_padrao: "https://api.meshy.ai/openapi/v2",
        site_chaves: "https://www.meshy.ai/settings/api",
        modelos: &[
            Modelo3d { id: "meshy-7.5", descricao: "Meshy 7.5 — o principal; textura PBR", texto: true, imagem: true, textura: true },
            Modelo3d {
                id: "meshy-6-lite",
                descricao: "Meshy 6 Lite — rascunho barato",
                texto: true,
                imagem: true,
                textura: false,
            },
        ],
        aviso: "A API exige um plano pago. Cancelar só devolve os créditos enquanto a tarefa está na fila. A Meshy pode treinar com os seus dados, a não ser que você recuse por e-mail.",
        prompt_max: 800,
    },
    Provedor3d {
        id: "fal",
        nome: "fal.ai (TRELLIS.2)",
        url_padrao: "https://queue.fal.run",
        site_chaves: "https://fal.ai/dashboard/keys",
        modelos: &[Modelo3d {
            id: "fal-ai/trellis-2",
            descricao: "TRELLIS.2 da Microsoft, hospedado pela fal; textura PBR",
            texto: false,
            imagem: true,
            textura: true,
        }],
        aviso: "Cancelar funciona também com a tarefa em andamento. Os termos da fal não dizem de quem é o modelo gerado.",
        prompt_max: 0,
    },
];

pub fn provedor(id: &str) -> Option<&'static Provedor3d> {
    PROVEDORES.iter().find(|p| p.id == id)
}

impl Provedor3d {
    pub fn modelo(&self, id: &str) -> Option<&'static Modelo3d> {
        if id.is_empty() { self.modelos.first() } else { self.modelos.iter().find(|m| m.id == id) }
    }
}

impl Modelo3d {
    pub fn faz(&self, t: Tipo) -> bool {
        match t {
            Tipo::Texto => self.texto,
            Tipo::Imagem => self.imagem,
            Tipo::Textura => self.textura,
            Tipo::Refino | Tipo::Otimizar | Tipo::Cabelo => false, // só neste computador; `conferir` recusa antes
        }
    }
}

/// Um pedido HTTP a montar. O corpo é JSON, ou um arquivo num formulário.
pub enum Corpo {
    Nada,
    Json(Value),
    /// multipart com um campo `file` (a Tripo recebe os arquivos assim)
    Arquivo {
        nome: &'static str,
        tipo: &'static str,
        bytes: std::sync::Arc<Vec<u8>>,
    },
}

pub struct Chamada3d {
    pub metodo: &'static str,
    pub url: String,
    pub corpo: Corpo,
}

impl Chamada3d {
    fn nova(metodo: &'static str, url: String, corpo: Corpo) -> Self {
        Self { metodo, url, corpo }
    }
}

/// O que uma consulta disse.
#[derive(Debug, Default, PartialEq)]
pub struct Consulta {
    pub fim: Option<Result<Saida, String>>,
    /// 0 a 1; `None` = o provedor não informa
    pub progresso: Option<f32>,
    pub na_fila: bool,
    pub custo: Option<Custo>,
}

#[derive(Debug, Default, PartialEq)]
pub struct Saida {
    pub glb: String,
    pub previa: Option<String>,
}

pub fn cabecalhos(p: &Provedor3d, chave: &str) -> Vec<(String, String)> {
    match p.id {
        "fal" => vec![
            ("authorization".into(), format!("Key {chave}")),
            // a fal guarda o pedido e a resposta por 90 dias, a não ser que se peça para não guardar
            ("x-fal-store-io".into(), "0".into()),
        ],
        _ => vec![("authorization".into(), format!("Bearer {chave}"))],
    }
}

fn data_url(tipo: &str, bytes: &[u8]) -> String {
    use base64::Engine;
    format!("data:{tipo};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes))
}

const PNG: &str = "image/png";
const GLB: &str = "model/gltf-binary";

/// Os arquivos que precisam subir antes de criar (só a Tripo; as outras recebem dentro do pedido).
pub fn envios(p: &Provedor3d, base: &str, e: &Entrada) -> Vec<Chamada3d> {
    if p.id != "tripo" {
        return Vec::new();
    }
    let sobe = |nome, tipo, bytes: &std::sync::Arc<Vec<u8>>| {
        Chamada3d::nova("POST", format!("{base}/files"), Corpo::Arquivo { nome, tipo, bytes: bytes.clone() })
    };
    e.malha.iter().map(|b| sobe("modelo.glb", GLB, b)).chain(e.imagem.iter().map(|b| sobe("imagem.png", PNG, b))).collect()
}

/// O token de um arquivo enviado.
pub fn token_do_envio(v: &Value) -> Option<String> {
    v["data"]["file_token"].as_str().map(String::from)
}

/// O pedido que cria a tarefa. `tokens`: os de `envios`, na mesma ordem (malha, imagem).
pub fn criar(p: &Provedor3d, base: &str, q: &Pedido3d, e: &Entrada, tokens: &[String]) -> Chamada3d {
    let modelo = p.modelo(&q.modelo).map_or("", |m| m.id);
    let (caminho, mut c) = match p.id {
        "tripo" => {
            let qualidade = if q.alta { "detailed" } else { "standard" };
            let mut tokens = tokens.iter();
            match q.tipo {
                Tipo::Texto | Tipo::Imagem => {
                    let mut c = json!({ "model": modelo, "texture": q.textura, "pbr": q.textura && q.pbr });
                    if q.textura {
                        c["texture_quality"] = json!(qualidade);
                    }
                    if q.tipo == Tipo::Texto {
                        c["prompt"] = json!(q.prompt);
                        ("/generation/text-to-model", c)
                    } else {
                        c["input"] = json!(tokens.next());
                        ("/generation/image-to-model", c)
                    }
                }
                Tipo::Textura | Tipo::Refino | Tipo::Otimizar | Tipo::Cabelo => {
                    // sem `model`: a textura tem as versões dela, e a padrão é a atual
                    let mut c = json!({ "input": tokens.next(), "pbr": q.pbr, "texture_quality": qualidade });
                    c["texture_prompt"] = match tokens.next() {
                        Some(t) => json!({ "image": t }),
                        None => json!({ "text": q.prompt }),
                    };
                    ("/models/texture", c)
                }
            }
        }
        "meshy" => {
            let lite = modelo == "meshy-6-lite";
            let mut c = json!({ "target_formats": ["glb"] });
            if q.tipo == Tipo::Textura || q.textura {
                c["texture_model"] = json!(if lite { "meshy-6-lite" } else { "meshy-7" });
                c["enable_pbr"] = json!(q.pbr);
                c["texture_resolution"] = json!(if q.alta && !lite { "4k" } else { "2k" });
            } else {
                c["should_texture"] = json!(false);
            }
            let imagem = e.imagem.as_ref().map(|b| data_url(PNG, b));
            match q.tipo {
                Tipo::Texto => {
                    c["ai_model"] = json!(modelo);
                    c["prompt"] = json!(q.prompt);
                    ("/text-to-3d", c)
                }
                Tipo::Imagem => {
                    c["ai_model"] = json!(modelo);
                    c["image_url"] = json!(imagem);
                    ("/image-to-3d", c)
                }
                Tipo::Textura | Tipo::Refino | Tipo::Otimizar | Tipo::Cabelo => {
                    c["model_url"] = json!(e.malha.as_ref().map(|b| data_url(GLB, b)));
                    // uma guia só: com as duas, a API recusa
                    match imagem {
                        Some(i) => c["texture_image_url"] = json!(i),
                        None => c["texture_prompt"] = json!(q.prompt),
                    }
                    ("/retexture", c)
                }
            }
        }
        _ => {
            let mut c = json!({ "image_url": e.imagem.as_ref().map(|b| data_url(PNG, b)), "resolution": resolucao_fal(q) });
            if q.tipo == Tipo::Textura {
                c["mesh_url"] = json!(e.malha.as_ref().map(|b| data_url(GLB, b)));
                ("/fal-ai/trellis-2/retexture", c)
            } else {
                c["texture_size"] = json!(if q.alta { 4096 } else { 2048 });
                if let Some(f) = q.faces {
                    // a fal conta vértices: numa malha fechada, cerca de metade dos triângulos
                    c["decimation_target"] = json!((f / 2).clamp(5_000, 2_000_000));
                }
                ("/fal-ai/trellis-2", c)
            }
        }
    };
    if q.tipo != Tipo::Textura {
        match (p.id, q.faces) {
            ("tripo", Some(f)) => c["face_limit"] = json!(f),
            ("meshy", Some(f)) => {
                c["should_remesh"] = json!(true);
                c["target_polycount"] = json!(f.clamp(100, 300_000));
            }
            _ => {}
        }
        match (p.id, q.semente) {
            ("tripo", Some(s)) => c["model_seed"] = json!(s),
            ("fal", Some(s)) => c["seed"] = json!(s),
            _ => {}
        }
    }
    Chamada3d::nova("POST", format!("{base}{caminho}"), Corpo::Json(c))
}

fn resolucao_fal(q: &Pedido3d) -> u32 {
    if q.alta { 1536 } else { 1024 }
}

/// O que identifica a tarefa no provedor (guardado: com isto dá para buscar o resultado depois de reabrir o motor).
pub fn referencia(p: &Provedor3d, resposta: &Value) -> Option<Value> {
    match p.id {
        "tripo" => resposta["data"]["task_id"].as_str().map(|i| json!({ "id": i })),
        "meshy" => resposta["id"].as_str().map(|i| json!({ "id": i })),
        // a fal manda os endereços prontos, e pede que se usem esses
        _ => resposta["request_id"].as_str().map(|i| {
            json!({ "id": i, "estado": resposta["status_url"], "resultado": resposta["response_url"], "cancelar": resposta["cancel_url"] })
        }),
    }
}

pub fn consultar(p: &Provedor3d, base: &str, r: &Value) -> Chamada3d {
    let id = r["id"].as_str().unwrap_or_default();
    let url = if p.id == "fal" { r["estado"].as_str().unwrap_or_default().to_string() } else { format!("{base}/tasks/{id}") };
    Chamada3d::nova("GET", url, Corpo::Nada)
}

/// O segundo passo da fal: o resultado tem endereço próprio.
pub fn resultado_a_parte(p: &Provedor3d, r: &Value) -> Option<Chamada3d> {
    (p.id == "fal").then(|| Chamada3d::nova("GET", r["resultado"].as_str().unwrap_or_default().to_string(), Corpo::Nada))
}

/// `None` = o provedor não tem como cancelar.
pub fn cancelar(p: &Provedor3d, base: &str, r: &Value) -> Option<Chamada3d> {
    match p.id {
        // na Meshy, apagar uma tarefa na fila devolve os créditos; em andamento, ela recusa (409)
        "meshy" => Some(Chamada3d::nova("DELETE", format!("{base}/tasks/{}", r["id"].as_str()?), Corpo::Nada)),
        "fal" => Some(Chamada3d::nova("PUT", r["cancelar"].as_str()?.to_string(), Corpo::Nada)),
        _ => None,
    }
}

fn texto(v: &Value) -> Option<String> {
    v.as_str().filter(|s| !s.is_empty()).map(String::from)
}

pub fn ler_consulta(p: &Provedor3d, v: &Value) -> Consulta {
    let porcento = |x: &Value| x.as_f64().map(|n| (n / 100.0).clamp(0.0, 1.0) as f32);
    match p.id {
        "tripo" => {
            let d = &v["data"];
            let fim = match d["status"].as_str().unwrap_or_default() {
                "success" => Some(match texto(&d["output"]["model_url"]) {
                    Some(glb) => Ok(Saida { glb, previa: texto(&d["output"]["rendered_image_url"]) }),
                    None => Err("a Tripo terminou, mas os arquivos já expiraram".into()),
                }),
                "failed" | "cancelled" | "banned" | "expired" => {
                    Some(Err(texto(&d["error_message"]).unwrap_or_else(|| "a Tripo não conseguiu gerar".into())))
                }
                _ => None, // queued, running e o que aparecer de novo: continua esperando
            };
            let custo = d["credits_consumed"].as_f64().map(|c| Custo {
                creditos: Some(c),
                usd: d["cost_amount"].as_str().and_then(|s| s.parse().ok()),
                // antes do fim, é só a reserva
                origem: if matches!(fim, Some(Ok(_))) { "informado".into() } else { "reservado".into() },
            });
            Consulta { fim, progresso: porcento(&d["progress"]), na_fila: d["status"] == "queued", custo }
        }
        "meshy" => {
            let fim = match v["status"].as_str().unwrap_or_default() {
                "SUCCEEDED" => Some(match texto(&v["output"]["model_urls"]["glb"]) {
                    Some(glb) => Ok(Saida { glb, previa: texto(&v["output"]["thumbnail_url"]) }),
                    None => Err("a Meshy terminou, mas não mandou o .glb".into()),
                }),
                "FAILED" | "CANCELED" => {
                    Some(Err(texto(&v["task_error"]["message"]).unwrap_or_else(|| "a Meshy não conseguiu gerar".into())))
                }
                _ => None,
            };
            let custo = v["consumed_credits"].as_f64().map(|c| Custo {
                creditos: Some(c),
                usd: None,
                origem: if fim.is_some() { "informado".into() } else { "reservado".into() },
            });
            Consulta { fim, progresso: porcento(&v["progress"]), na_fila: v["status"] == "PENDING", custo }
        }
        _ => {
            // na fal, falha e cancelamento também chegam como COMPLETED, com `error`
            let fim = (v["status"] == "COMPLETED").then(|| match texto(&v["error"]) {
                Some(e) => Err(e),
                None => Ok(Saida::default()),
            });
            Consulta { fim, progresso: None, na_fila: v["status"] == "IN_QUEUE", custo: None }
        }
    }
}

/// O resultado da fal (o `.glb`; ela não manda prévia do TRELLIS.2).
pub fn ler_resultado_a_parte(v: &Value) -> Result<Saida, String> {
    texto(&v["model_glb"]["url"]).map(|glb| Saida { glb, previa: None }).ok_or_else(|| "a fal terminou, mas não mandou o .glb".into())
}

// ─── custo e saldo ───────────────────────────────────────────────────────────────────────────────

/// O preço da tabela publicada (na data de `DATA_DA_TABELA`).
pub fn custo_de_tabela(p: &Provedor3d, q: &Pedido3d) -> Option<Custo> {
    let modelo = p.modelo(&q.modelo)?.id;
    let (creditos, usd) = match (p.id, q.tipo) {
        ("tripo", Tipo::Textura) => (if q.alta { 20.0 } else { 10.0 }, None),
        ("tripo", t) => {
            let base = match (modelo, t) {
                ("v3.1-20260211", Tipo::Texto) => 10.0,
                ("v3.1-20260211", _) => 20.0,
                _ => 30.0,
            };
            (base + if !q.textura { 0.0 } else if q.alta { 20.0 } else { 10.0 }, None)
        }
        ("meshy", Tipo::Textura) => (10.0, None),
        ("meshy", _) => (if modelo == "meshy-6-lite" { 5.0 } else { 20.0 } + if q.textura { 10.0 } else { 0.0 }, None),
        ("fal", Tipo::Textura) => (0.0, Some(if q.alta { 0.24 } else { 0.20 })),
        ("fal", _) => (0.0, Some(if q.alta { 0.35 } else { 0.30 })),
        _ => return None,
    };
    // 1 crédito da Tripo = US$ 0,01; o da Meshy depende do plano
    let usd = usd.or_else(|| (p.id == "tripo").then_some(creditos / 100.0));
    Some(Custo { creditos: (creditos > 0.0).then_some(creditos), usd, origem: "tabela".into() })
}

/// A estimativa pela API (só a fal tem). Vai só o tamanho pedido: a imagem da pessoa não sai para estimar.
pub fn estimativa(p: &Provedor3d, base: &str, q: &Pedido3d) -> Option<Chamada3d> {
    if p.id != "fal" {
        return None;
    }
    // a estimativa mora noutro endereço; com a URL trocada (proxy, teste), no mesmo
    let host = if base == p.url_padrao { "https://api.fal.ai" } else { base };
    let endpoint = if q.tipo == Tipo::Textura { "fal-ai/trellis-2/retexture" } else { "fal-ai/trellis-2" };
    let corpo = json!({ "items": [{ "endpoint_id": endpoint, "input": { "image_url": "https://example.com/imagem.png", "resolution": resolucao_fal(q) } }] });
    Some(Chamada3d::nova("POST", format!("{host}/v1/models/pricing/estimate"), Corpo::Json(corpo)))
}

pub fn ler_estimativa(v: &Value) -> Option<Custo> {
    let usd = v["cost_total"].as_str().and_then(|s| s.parse::<f64>().ok()).filter(|x| *x > 0.0)?;
    let exata = v["status"] == "complete" && v["confidence"] == "exact";
    Some(Custo { creditos: None, usd: Some(usd), origem: if exata { "estimado pelo provedor".into() } else { "estimado pelo provedor (aproximado)".into() } })
}

pub fn saldo(p: &Provedor3d, base: &str) -> Chamada3d {
    let url = match p.id {
        "tripo" => format!("{base}/account/balance"),
        "meshy" => format!("{base}/balance"),
        _ => format!("{}/v1/account/billing?expand=credits", if base == p.url_padrao { "https://api.fal.ai" } else { base }),
    };
    Chamada3d::nova("GET", url, Corpo::Nada)
}

/// O saldo em créditos e/ou dólares; `None` = a resposta não trouxe.
pub fn ler_saldo(p: &Provedor3d, v: &Value) -> Option<Custo> {
    let origem = "informado".to_string();
    match p.id {
        "tripo" => Some(Custo {
            creditos: Some(v["data"]["balance"].as_f64()?),
            usd: v["data"]["balance_amount"].as_str().and_then(|s| s.parse().ok()),
            origem,
        }),
        "meshy" => Some(Custo { creditos: Some(v["balance"].as_f64()?), usd: None, origem }),
        _ => {
            let b = &v["credits"]["current_balance"];
            Some(Custo { creditos: None, usd: Some(b.as_f64().or_else(|| b.as_str()?.parse().ok())?), origem })
        }
    }
}
