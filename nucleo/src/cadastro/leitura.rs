//! O que é este modelo? Lê um repositório do Hugging Face, ou uma pasta ou arquivo da pessoa, e preenche o cadastro sozinho, antes
//! de baixar qualquer peso: só a lista de arquivos, o `config.json` e o começo do arquivo de pesos. O que não dá para saber fica em
//! branco e vai em `em_branco`; o que o motor não roda é recusado com o motivo.

use super::cabecalho::{self, Cabecalho, Tipo};
use super::{Adicionado, Origem, Parte};
use crate::baixar::NoRepositorio;
use crate::baixaveis::UsoComercial;
use crate::huggingface::{self, Maquina, SITE, Veredito};
use crate::{catalogo, imagens, som, tresd, voz};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::Read;
use std::path::{Path, PathBuf};

/// O que a pessoa informou.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Pedido {
    pub origem: Origem,
    /// `dono/nome`, um endereço do Hugging Face, ou o caminho da pasta ou do arquivo
    pub endereco: String,
    /// qual, quando há mais de um (o que veio em `escolhas`)
    pub arquivo: String,
}

/// Um dos modelos do mesmo lugar.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Escolha {
    pub arquivo: String,
    pub formato: String,
    pub bytes: u64,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Leitura {
    /// `None` = falta dizer qual das `escolhas`
    pub modelo: Option<Adicionado>,
    pub escolhas: Vec<Escolha>,
    /// o que conferir antes de salvar
    pub avisos: Vec<String>,
    /// os campos que o motor não conseguiu preencher
    pub em_branco: Vec<&'static str>,
    /// só texto: os formatos dos pesos e do cache que este modelo aceita (`catalogo::formatos`)
    pub formatos: Value,
}

/// O que o começo do arquivo e o nome dizem.
#[derive(Debug, PartialEq)]
pub struct Reconhecido {
    pub funcao: &'static str,
    pub familia: &'static str,
    pub base: &'static str,
    pub avisos: Vec<String>,
}

const ACEITOS: &str = "Imagem aceita variações de Z-Image, SDXL, Qwen-Image, MiniMax-H3-Image e LTX-2.3; áudio, versões do VoxCPM2, do ACE-Step 1.5 Turbo e do MOSS-SoundEffect v2; audição, modelos Whisper do whisper.cpp; 3D, versões do TripoSR e do TRELLIS.2; texto, pesos em safetensors das arquiteturas que o motor executa.";

// ─── reconhecer ──────────────────────────────────────────────────────────────────────────────────

/// `dica`: tudo o que tem nome (repositório, arquivo, modelo de origem), em minúsculas.
pub fn reconhecer(c: &Cabecalho, bytes: u64, dica: &str) -> Result<Reconhecido, String> {
    let sim = |funcao, familia, base, avisos: Vec<String>| Ok(Reconhecido { funcao, familia, base, avisos });
    let tem = |p: &str| dica.contains(p);
    if c.algum(|t| t.contains("lora_") || t.contains(".lora")) {
        return Err("é um LoRA (um complemento), não um modelo inteiro: o motor ainda não usa LoRA".into());
    }
    match c.tipo {
        Tipo::Ggml => return whisper(&c.whisper),
        Tipo::Pytorch if tem("triposr") => {
            let aviso =
                "um checkpoint do PyTorch não diz por dentro que modelo é: vale o nome. Se não for um TripoSR, ele falha ao gerar".into();
            return sim("3d", "TripoSR", tresd::modelos::TRIPOSR, vec![aviso]);
        }
        Tipo::Pytorch => return Err(format!("é um checkpoint do PyTorch, e o motor só lê assim o TripoSR. {ACEITOS}")),
        Tipo::Desconhecido => return Err(format!("não reconheci o formato do arquivo. {ACEITOS}")),
        Tipo::Gguf | Tipo::Safetensors => {}
    }
    let arquitetura = c.dado("general.architecture");
    if arquitetura == "audiocpp" {
        return match c.dado("audiocpp.model_spec.family") {
            "voxcpm2" if bytes < 2_300_000_000 => sim("voz", "VoxCPM2", voz::local::Q4.nome, vec![]),
            "voxcpm2" => sim("voz", "VoxCPM2", voz::local::Q8.nome, vec![]),
            "ace_step" if c.dado("audiocpp.model_spec.json").contains("dit_turbo") => {
                sim("musica", "ACE-Step 1.5", "ace-step-1.5-turbo", vec![])
            }
            "ace_step" => Err("é um ACE-Step que não é o Turbo: o motor só gera com os passos do Turbo".into()),
            "moss_soundeffect" => sim("efeito", "MOSS-SoundEffect", "moss-soundeffect-v2", vec![]),
            outra => Err(format!("é um modelo de áudio da família \"{outra}\", que o motor não executa. {ACEITOS}")),
        };
    }
    if arquitetura.starts_with("trellis2") {
        return Err("é só uma parte do TRELLIS.2: informe a pasta com todas as partes".into());
    }
    // ─── imagem ───
    let conferir = |familia: &str| format!("reconheci {familia} pelo nome: confira se é mesmo antes de salvar");
    if c.algum(|t| t.starts_with("model.diffusion_model.input_blocks.")) {
        if !c.algum(|t| t.starts_with("conditioner.embedders.1.")) {
            return Err("é um Stable Diffusion mais antigo (1.x ou 2.x) ou um SDXL sem os leitores de texto: o motor roda o SDXL com tudo num arquivo só".into());
        }
        return sim("imagem", "SDXL", "pony-v6-xl", vec![]);
    }
    if c.tensor("cap_embedder.0.weight").is_some() && c.algum(|t| t.contains("context_refiner.")) {
        let aviso = (!tem("turbo")).then(|| {
            "não achei \"Turbo\" no nome: o motor gera com os passos do Z-Image-Turbo, e o Z-Image comum sai ruim assim".to_string()
        });
        return sim("imagem", "Z-Image", "z-image-turbo", aviso.into_iter().collect());
    }
    let qwen_21 = tem("qwen-image-2.1") || tem("qwen_image_2.1") || tem("qwen-image-2_1");
    if qwen_21 {
        let base = if tem("turbo") { "qwen-image-2.1-turbo" } else { "qwen-image-2.1" };
        return sim("imagem", "Qwen-Image 2.1", base, vec![conferir("o Qwen-Image 2.1")]);
    }
    if arquitetura == "qwen_image" || (c.tensor("img_in.weight").is_some() && c.algum(|t| t.contains("transformer_blocks.0.txt_mlp"))) {
        if tem("layered") {
            return Err("é um Qwen-Image Layered (camadas), que o motor não executa".into());
        }
        if tem("edit") {
            let aviso = (!tem("2511")).then(|| {
                "o motor edita com os ajustes do Qwen-Image Edit 2511; numa versão anterior o resultado pode sair pior".to_string()
            });
            return sim("imagem", "Qwen-Image Edit", "qwen-image-edit-2511", aviso.into_iter().collect());
        }
        return sim("imagem", "Qwen-Image", "qwen-image-2512", vec![]);
    }
    if tem("minimax-h3-image") || tem("minimax_h3_image") {
        return sim("imagem", "MiniMax-H3-Image", "minimax-h3-image", vec![conferir("o MiniMax-H3-Image")]);
    }
    if tem("ltx-2.3") || tem("ltx2.3") || tem("ltx_2.3") {
        return sim("imagem", "LTX-2.3", "ltx-2.3", vec![conferir("o LTX-2.3")]);
    }
    if !arquitetura.is_empty() && c.tipo == Tipo::Gguf {
        return Err(format!(
            "é um GGUF de \"{arquitetura}\", que o motor não executa (modelos de texto: só os pesos em safetensors). {ACEITOS}"
        ));
    }
    Err(format!("os pesos não são de uma família que o motor executa. {ACEITOS}"))
}

/// Os números do começo de um `ggml` do whisper.cpp, na ordem em que ele os grava.
fn whisper(n: &[i32]) -> Result<Reconhecido, String> {
    let ruim = || "o começo do arquivo não é de um Whisper que o whisper.cpp abra".to_string();
    let &[vocabulario, 1500, audio, _, camadas, 448, texto, _, camadas_texto, mels, _] = n else { return Err(ruim()) };
    let medida = |v: i32| (128..=2048).contains(&v) && v % 64 == 0;
    if !(51_864..=51_866).contains(&vocabulario)
        || !medida(audio)
        || !medida(texto)
        || !(1..=48).contains(&camadas)
        || !(1..=48).contains(&camadas_texto)
        || !matches!(mels, 80 | 128)
    {
        return Err(ruim());
    }
    let avisos = if vocabulario == 51_864 { vec!["este Whisper só entende inglês".into()] } else { vec![] };
    Ok(Reconhecido { funcao: "transcricao", familia: "Whisper", base: "", avisos })
}

// ─── os nomes ────────────────────────────────────────────────────────────────────────────────────

fn pedacos(nome: &str) -> Vec<String> {
    nome.to_lowercase().split(['-', '_', '.', ' ']).filter(|p| !p.is_empty()).map(String::from).collect()
}

/// "q8", "q6", "bf16"… se o nome do arquivo diz.
pub fn formato_do_nome(nome: &str) -> String {
    for p in pedacos(nome) {
        let achado = match p.as_str() {
            "bf16" | "fp8" | "int8" => p.clone(),
            "f16" | "fp16" => "f16".into(),
            "f32" | "fp32" => "f32".into(),
            _ => match p.strip_prefix("iq").or_else(|| p.strip_prefix('q')) {
                Some(n) if n.len() == 1 && n.starts_with(|c: char| ('2'..='8').contains(&c)) => format!("q{n}"),
                _ => continue,
            },
        };
        return achado;
    }
    String::new()
}

/// O nome sem o formato: dois arquivos com a mesma raiz são o mesmo modelo.
fn raiz(nome: &str) -> String {
    let do_formato = |p: &str| {
        matches!(
            p,
            "k" | "s"
                | "m"
                | "l"
                | "xs"
                | "xl"
                | "0"
                | "1"
                | "bf16"
                | "f16"
                | "fp16"
                | "f32"
                | "fp32"
                | "fp8"
                | "int8"
                | "scaled"
                | "e4m3fn"
        ) || p.strip_prefix("iq").or_else(|| p.strip_prefix('q')).is_some_and(|n| n.len() == 1 && n.chars().all(|c| c.is_ascii_digit()))
    };
    pedacos(nome).into_iter().filter(|p| !do_formato(p)).collect::<Vec<_>>().join("-")
}

fn nome_do_arquivo(p: &str) -> &str {
    p.rsplit(['/', '\\']).next().unwrap_or(p)
}

fn sem_extensao(p: &str) -> &str {
    let n = nome_do_arquivo(p);
    n.rsplit_once('.').map_or(n, |x| x.0)
}

/// Pode ser um arquivo de pesos inteiro de um modelo que não é de texto?
fn de_pesos(nome: &str, bytes: u64) -> bool {
    let n = nome_do_arquivo(nome).to_lowercase();
    let tipo =
        n.ends_with(".gguf") || n.ends_with(".safetensors") || n.ends_with(".ckpt") || (n.ends_with(".bin") && n.starts_with("ggml"));
    tipo && bytes > 20 << 20 && !n.contains("mmproj") && !n.contains("-of-0")
}

/// (o nome para a tela, o uso comercial) da etiqueta de licença do Hugging Face. O que não é certo fica "desconhecido": a pessoa
/// confere.
pub fn licenca_da_etiqueta(etiqueta: &str) -> (String, UsoComercial) {
    use UsoComercial::*;
    let (nome, uso) = match etiqueta {
        "" | "unknown" => ("", Desconhecido),
        "other" => ("própria do modelo: leia na página dele", Desconhecido),
        "apache-2.0" => ("Apache 2.0", Livre),
        "mit" => ("MIT", Livre),
        "bsd-3-clause" => ("BSD 3-Clause", Livre),
        "cc0-1.0" => ("CC0 1.0", Livre),
        "cc-by-4.0" => ("CC BY 4.0 (com crédito)", Livre),
        "openrail++" | "creativeml-openrail-m" | "openrail" | "bigscience-openrail-m" => ("OpenRAIL", ComLimite),
        "gemma" => ("Gemma Terms of Use", ComLimite),
        "llama3" | "llama3.1" | "llama3.2" | "llama3.3" => ("Llama Community License", ComLimite),
        e if e.contains("-nc") => (e, Proibido),
        e => (e, Desconhecido),
    };
    (nome.into(), uso)
}

// ─── juntar ──────────────────────────────────────────────────────────────────────────────────────

/// As outras partes, que vêm do modelo do catálogo, e o pico: o da base, mais ou menos a diferença do tamanho dos pesos.
fn completar(a: &mut Adicionado) {
    let bytes: u64 = a.partes.iter().filter(|p| !p.do_catalogo).map(|p| p.bytes).sum();
    let (outras, da_base, uso): (Vec<Parte>, u64, crate::nivel::Uso) = match a.funcao.as_str() {
        "imagem" => {
            let Some(b) = imagens::modelos::achar(&a.base) else { return };
            let parte = |(papel, nome, bytes): (&str, &str, u64)| Parte {
                papel: papel.into(),
                nome: nome.into(),
                bytes,
                do_catalogo: true,
                ..Default::default()
            };
            (b.outras_partes().into_iter().map(parte).collect(), b.bytes_dos_pesos(), b.uso)
        }
        "musica" | "efeito" => {
            let Some(b) = som::modelos::achar(&a.base) else { return };
            (vec![], b.bytes_dos_pesos(), b.uso)
        }
        "voz" => {
            let b = if a.base == voz::local::Q4.nome { &voz::local::Q4 } else { &voz::local::Q8 };
            (vec![], b.bytes_dos_pesos(), b.uso)
        }
        "3d" => {
            let Some(b) = tresd::modelos::achar(&a.base) else { return };
            (vec![], b.bytes_dos_pesos(), crate::nivel::Uso { vram: b.pico.vram, ram: b.pico.ram, medido: false })
        }
        // o Whisper: medido nos do catálogo, ~690 MB além de ~1,45 vez o arquivo
        "transcricao" => (vec![], 0, crate::nivel::Uso { vram: 0, ram: 690_000_000 + bytes * 45 / 100, medido: false }),
        _ => return,
    };
    a.partes.retain(|p| !p.do_catalogo);
    a.partes.extend(outras);
    let ajustar = |pico: u64| if pico == 0 { 0 } else { (pico + bytes).saturating_sub(da_base).max(pico / 4) };
    (a.vram, a.ram) = (ajustar(uso.vram), ajustar(uso.ram));
}

fn terminar(mut a: Adicionado, mut avisos: Vec<String>, r: Option<Reconhecido>) -> Leitura {
    if let Some(r) = r {
        (a.funcao, a.familia, a.base) = (r.funcao.into(), r.familia.into(), r.base.into());
        let habilidade = if r.funcao == "transcricao" { "audicao" } else { r.funcao };
        a.possiveis = vec![habilidade.into()];
        avisos.extend(r.avisos);
        completar(&mut a);
    }
    a.habilidades = a.possiveis.clone();
    let mut em_branco = Vec::new();
    if a.licenca.is_empty() {
        em_branco.push("licenca");
    }
    if a.uso_comercial.is_empty() || a.uso_comercial == "desconhecido" {
        a.uso_comercial = "desconhecido".into();
        em_branco.push("uso_comercial");
    }
    if a.funcao != "texto" && a.partes.first().is_some_and(|p| p.formato.is_empty()) {
        em_branco.push("formato");
    }
    if a.funcao == "texto" && a.contexto_max == 0 {
        em_branco.push("contexto");
    }
    Leitura { modelo: Some(a), avisos, em_branco, ..Default::default() }
}

/// As capacidades do motor neste modelo de texto, como habilidades.
fn habilidades_de_texto(c: &catalogo::Capacidades) -> Vec<String> {
    [("texto", c.texto), ("visao", c.imagem), ("audicao", c.audio)].into_iter().filter(|x| x.1).map(|x| x.0.into()).collect()
}

/// Qual dos arquivos? Um só, ou o que a pessoa escolheu; senão, a lista para ela escolher.
fn qual<'a>(candidatos: &[&'a NoRepositorio], pedido: &str) -> Result<&'a NoRepositorio, Vec<Escolha>> {
    match candidatos {
        [um] if pedido.is_empty() => Ok(um),
        l => l.iter().find(|a| a.nome == pedido).copied().ok_or_else(|| {
            l.iter().take(200).map(|a| Escolha { arquivo: a.nome.clone(), formato: formato_do_nome(&a.nome), bytes: a.bytes }).collect()
        }),
    }
}

// ─── Hugging Face ────────────────────────────────────────────────────────────────────────────────

/// O endereço de um arquivo (`…/dono/nome/blob/main/pasta/x.gguf`) → o caminho dele no repositório.
fn arquivo_do_endereco(endereco: &str) -> String {
    let e = endereco.trim().split(['?', '#']).next().unwrap_or_default();
    let mut partes = e.strip_prefix(SITE).unwrap_or(e).trim_start_matches('/').splitn(5, '/');
    match (partes.nth(2), partes.nth(1)) {
        (Some("blob" | "resolve"), Some(caminho)) => caminho.trim_end_matches('/').to_string(),
        _ => String::new(),
    }
}

fn url_do_arquivo(repo: &str, versao: &str, nome: &str) -> String {
    let caminho = nome.split('/').map(huggingface::codificar).collect::<Vec<_>>().join("/");
    format!("{SITE}/{repo}/resolve/{versao}/{caminho}")
}

fn comeco_da_rede(url: &str, bytes: u64, token: Option<&str>) -> Result<Cabecalho, String> {
    let mut c = Cabecalho::default();
    for n in cabecalho::TENTATIVAS {
        c = cabecalho::ler(&huggingface::comeco(url, token, n)?);
        if c.basta() || n >= bytes {
            break;
        }
    }
    Ok(c)
}

pub fn ler_do_hf(p: &Pedido, token: Option<&str>, pasta_modelos: &Path) -> Result<Leitura, String> {
    let repo = huggingface::como_repositorio(&p.endereco).ok_or("informe dono/nome ou o endereço da página do modelo no Hugging Face")?;
    let ficha = huggingface::ficha(&repo, token)?;
    let versao = ficha["sha"].as_str().unwrap_or("main").to_string();
    let etiquetas: Vec<&str> = ficha["tags"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let (licenca, uso) = licenca_da_etiqueta(etiquetas.iter().find_map(|t| t.strip_prefix("license:")).unwrap_or_default());
    let arquivos = crate::baixar::arquivos_do_repositorio(&repo, &versao, token)?;
    let pedido = if p.arquivo.is_empty() { arquivo_do_endereco(&p.endereco) } else { p.arquivo.clone() };
    let novo = Adicionado {
        nome: catalogo::nome_do_repositorio(&repo).to_string(),
        repositorio: repo.clone(),
        versao: versao.clone(),
        licenca,
        licenca_url: format!("{SITE}/{repo}"),
        uso_comercial: uso.nome().into(),
        ..Default::default()
    };
    let na_raiz = |n: &str| arquivos.iter().any(|a| a.nome == n);

    // o TRELLIS.2 são vários arquivos com nomes certos
    let conjuntos = trellis_nas_pastas(&arquivos);
    if !conjuntos.is_empty() {
        let dir = conjuntos.iter().find(|(d, ..)| *d == pedido).or(if conjuntos.len() == 1 { conjuntos.first() } else { None });
        let Some((_, base, partes)) = dir else {
            let e = |(d, _, l): &(String, &str, Vec<NoRepositorio>)| Escolha {
                arquivo: d.clone(),
                formato: formato_do_nome(d),
                bytes: l.iter().map(|a| a.bytes).sum(),
            };
            return Ok(Leitura { escolhas: conjuntos.iter().map(e).collect(), ..Default::default() });
        };
        let parte = |a: &NoRepositorio| Parte {
            papel: "pesos".into(),
            nome: nome_do_arquivo(&a.nome).into(),
            url: url_do_arquivo(&repo, &versao, &a.nome),
            bytes: a.bytes,
            sha256: a.sha256.clone().unwrap_or_default(),
            formato: formato_do_nome(&pedido),
            ..Default::default()
        };
        let a = Adicionado { partes: partes.iter().map(parte).collect(), ..novo };
        let r = Reconhecido { funcao: "3d", familia: "TRELLIS.2", base, avisos: vec![] };
        return Ok(terminar(a, vec![], Some(r)));
    }

    let candidatos: Vec<&NoRepositorio> = arquivos.iter().filter(|a| de_pesos(&a.nome, a.bytes)).collect();
    let de_texto = na_raiz("config.json")
        && na_raiz("tokenizer.json")
        && arquivos.iter().any(|a| !a.nome.contains('/') && a.nome.ends_with(".safetensors"));
    if pedido.is_empty() && (de_texto || candidatos.is_empty()) {
        return texto_do_hf(novo, token, pasta_modelos);
    }
    let a = match qual(&candidatos, &pedido) {
        Ok(a) => a,
        Err(_) if !pedido.is_empty() && !arquivos.iter().any(|a| a.nome == pedido) => return Err(format!("não achei {pedido} em {repo}")),
        Err(_) if !pedido.is_empty() => return Err(format!("{pedido} não é um arquivo de pesos que o motor leia. {ACEITOS}")),
        Err(escolhas) => return Ok(Leitura { escolhas, ..Default::default() }),
    };
    let url = url_do_arquivo(&repo, &versao, &a.nome);
    let cab = comeco_da_rede(&url, a.bytes, token)?;
    let origens = etiquetas.iter().filter_map(|t| t.strip_prefix("base_model:")).collect::<Vec<_>>().join(" ");
    let r = reconhecer(&cab, a.bytes, &format!("{repo} {} {origens}", a.nome).to_lowercase())?;
    if r.funcao == "transcricao" && a.sha256.is_none() {
        return Err("o Hugging Face não publica o SHA-256 deste arquivo, e sem ele o motor não abre um Whisper".into());
    }
    let em_parte = |x: &NoRepositorio| Parte {
        papel: "pesos".into(),
        nome: nome_do_arquivo(&x.nome).into(),
        url: url_do_arquivo(&repo, &versao, &x.nome),
        bytes: x.bytes,
        sha256: x.sha256.clone().unwrap_or_default(),
        formato: formato_do_nome(&x.nome),
        ..Default::default()
    };
    let r_deste = raiz(nome_do_arquivo(&a.nome));
    let variantes = candidatos
        .iter()
        .filter(|x| x.nome != a.nome && raiz(nome_do_arquivo(&x.nome)) == r_deste)
        // o caminho no repositório: é por ele que a tela pede a troca
        .map(|x| Parte { nome: x.nome.clone(), ..em_parte(x) })
        .collect();
    let mut avisos = Vec::new();
    if a.sha256.is_none() {
        avisos.push("o Hugging Face não publica o SHA-256 deste arquivo: o motor só confere o tamanho".to_string());
    }
    // o arquivo diz mais que o repositório, quando há vários nele
    let nome = if candidatos.len() > 1 { sem_extensao(&a.nome).to_string() } else { novo.nome.clone() };
    Ok(terminar(Adicionado { nome, partes: vec![em_parte(a)], variantes, ..novo }, avisos, Some(r)))
}

fn texto_do_hf(novo: Adicionado, token: Option<&str>, pasta_modelos: &Path) -> Result<Leitura, String> {
    let a = huggingface::detalhar(&novo.repositorio, token, &Maquina::desta(), pasta_modelos)?;
    match a.veredito {
        Veredito::Roda | Veredito::NaoCabe => {}
        Veredito::NaoRoda => return Err(format!("{}. {ACEITOS}", a.motivo)),
        _ => return Err(a.motivo),
    }
    let cfg = huggingface::config_conferida(&a).unwrap_or_default();
    let contexto_max = catalogo::contexto_max(&cfg);
    let mut avisos = Vec::new();
    if a.veredito == Veredito::NaoCabe {
        avisos.push(format!("não cabe nesta máquina: {}", a.motivo));
    }
    let m = Adicionado {
        id: a.pasta.clone(),
        funcao: "texto".into(),
        familia: a.arquitetura.clone(),
        partes: vec![Parte { papel: "pesos".into(), bytes: a.bytes_download, ..Default::default() }],
        possiveis: habilidades_de_texto(&catalogo::capacidades(&a.arquitetura, &cfg)),
        contexto: contexto_max,
        contexto_max,
        ram: a.bytes_memoria,
        vram: if a.onde.starts_with("gpu") { a.bytes_memoria } else { 0 },
        ..novo
    };
    Ok(Leitura { formatos: catalogo::formatos(&cfg), ..terminar(m, avisos, None) })
}

/// As pastas que têm um TRELLIS.2 inteiro: (pasta, base, arquivos). O codificador pode estar na raiz, que é o mesmo para todas.
fn trellis_nas_pastas(l: &[NoRepositorio]) -> Vec<(String, &'static str, Vec<NoRepositorio>)> {
    let mut pastas: Vec<String> = l
        .iter()
        .filter(|a| nome_do_arquivo(&a.nome) == "ss_flow.gguf")
        .map(|a| a.nome.rsplit_once('/').map_or(String::new(), |x| x.0.into()))
        .collect();
    pastas.sort();
    let mut v = Vec::new();
    for d in pastas {
        let em = |dir: &str, n: &str| {
            l.iter()
                .find(|a| if dir.is_empty() { a.nome == n } else { a.nome.strip_prefix(dir).and_then(|r| r.strip_prefix('/')) == Some(n) })
        };
        for base in [tresd::modelos::TRELLIS_1024, tresd::modelos::TRELLIS_512] {
            let nomes = tresd::modelos::achar(base).map(|m| m.nomes()).unwrap_or_default();
            let achados: Option<Vec<NoRepositorio>> = nomes.iter().map(|n| em(&d, n).or_else(|| em("", n)).cloned()).collect();
            if let Some(a) = achados {
                v.push((d.clone(), base, a));
                break;
            }
        }
    }
    v
}

// ─── da pessoa ───────────────────────────────────────────────────────────────────────────────────

pub fn comeco_do_disco(p: &Path) -> Result<Cabecalho, String> {
    let ruim = |e: std::io::Error| format!("não deu para ler {}: {e}", p.display());
    let bytes = p.metadata().map_err(ruim)?.len();
    let mut c = Cabecalho::default();
    for n in cabecalho::TENTATIVAS {
        let mut b = Vec::new();
        std::fs::File::open(p).map_err(ruim)?.take(n).read_to_end(&mut b).map_err(ruim)?;
        c = cabecalho::ler(&b);
        if c.basta() || n >= bytes {
            break;
        }
    }
    Ok(c)
}

/// `dados` e `pasta_modelos`: o que já é do motor não se aponta.
pub fn ler_do_disco(p: &Pedido, dados: &Path, pasta_modelos: &Path) -> Result<Leitura, String> {
    let digitado = p.endereco.trim().trim_matches('"');
    if digitado.is_empty() || !Path::new(digitado).is_absolute() {
        return Err(r"informe o caminho inteiro da pasta ou do arquivo, ex.: D:\modelos\meu-modelo".into());
    }
    let caminho = super::real(Path::new(digitado));
    if !caminho.exists() {
        return Err(format!("não achei {}", caminho.display()));
    }
    for do_motor in [dados, pasta_modelos] {
        if caminho.starts_with(super::real(do_motor)) {
            return Err("esta pasta já é do motor: os modelos de lá aparecem sozinhos na lista".into());
        }
    }
    if caminho.is_file() {
        return arquivo_do_disco(&caminho, vec![]);
    }
    let l: Vec<NoRepositorio> = std::fs::read_dir(&caminho)
        .map_err(|e| format!("não deu para abrir {}: {e}", caminho.display()))?
        .flatten()
        .filter_map(|e| {
            let m = e.path().metadata().ok().filter(|m| m.is_file())?;
            Some(NoRepositorio { nome: e.file_name().to_string_lossy().into_owned(), bytes: m.len(), sha256: None })
        })
        .collect();
    let nome = caminho.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let no_lugar = |a: &NoRepositorio| caminho.join(&a.nome).to_string_lossy().into_owned();
    if let Some((_, base, partes)) = trellis_nas_pastas(&l).into_iter().next() {
        let cab = comeco_do_disco(&caminho.join("ss_flow.gguf"))?;
        if !cab.dado("general.architecture").starts_with("trellis2") {
            return Err("os nomes são os do TRELLIS.2, mas os arquivos não são".into());
        }
        let parte = |a: &NoRepositorio| Parte {
            papel: "pesos".into(),
            nome: a.nome.clone(),
            caminho: no_lugar(a),
            bytes: a.bytes,
            ..Default::default()
        };
        let a = Adicionado {
            nome,
            origem: Origem::Local,
            caminho: caminho.to_string_lossy().into(),
            partes: partes.iter().map(parte).collect(),
            ..Default::default()
        };
        return Ok(terminar(a, vec![], Some(Reconhecido { funcao: "3d", familia: "TRELLIS.2", base, avisos: vec![] })));
    }
    if l.iter().any(|a| a.nome == "config.json") {
        return texto_do_disco(&caminho, nome);
    }
    let candidatos: Vec<&NoRepositorio> = l.iter().filter(|a| de_pesos(&a.nome, a.bytes)).collect();
    if candidatos.is_empty() {
        return Err(format!("não há um modelo que o motor leia em {}. {ACEITOS}", caminho.display()));
    }
    match qual(&candidatos, &p.arquivo) {
        Ok(a) => arquivo_do_disco(
            &caminho.join(&a.nome),
            candidatos.iter().filter(|x| x.nome != a.nome && raiz(&x.nome) == raiz(&a.nome)).map(|x| caminho.join(&x.nome)).collect(),
        ),
        Err(escolhas) => Ok(Leitura { escolhas, ..Default::default() }),
    }
}

fn arquivo_do_disco(p: &Path, variantes: Vec<PathBuf>) -> Result<Leitura, String> {
    let r = reconhecer(&comeco_do_disco(p)?, p.metadata().map_or(0, |m| m.len()), &p.to_string_lossy().to_lowercase())?;
    // estes programas recebem o caminho na linha de comando
    if matches!(r.funcao, "imagem" | "voz" | "musica" | "efeito") {
        super::caminho_para_programa(p)?;
    }
    let parte = |p: &Path| {
        let nome = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        Parte {
            papel: "pesos".into(),
            formato: formato_do_nome(&nome),
            caminho: p.to_string_lossy().into(),
            bytes: p.metadata().map_or(0, |m| m.len()),
            nome,
            ..Default::default()
        }
    };
    let a = Adicionado {
        nome: p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        origem: Origem::Local,
        caminho: p.to_string_lossy().into(),
        partes: vec![parte(p)],
        variantes: variantes.iter().map(|v| parte(v)).collect(),
        ..Default::default()
    };
    Ok(terminar(a, vec![], Some(r)))
}

fn texto_do_disco(pasta: &Path, nome: String) -> Result<Leitura, String> {
    let cfg: Value = std::fs::read(pasta.join("config.json"))
        .map_err(|e| e.to_string())
        .and_then(|b| serde_json::from_slice(&b).map_err(|e| e.to_string()))
        .map_err(|e| format!("o config.json não abre: {e}"))?;
    motor::arquiteturas::conferir(&cfg).map_err(|e| e.to_string())?;
    if !pasta.join("tokenizer.json").exists() {
        return Err("falta o tokenizer.json na pasta: o motor precisa dele".into());
    }
    catalogo::esquecer_pasta(pasta);
    let d = catalogo::ler_pasta(pasta).ok_or("faltam pesos na pasta (em safetensors), ou um download ficou pela metade")?;
    let a = Adicionado {
        nome,
        origem: Origem::Local,
        caminho: pasta.to_string_lossy().into(),
        funcao: "texto".into(),
        familia: d.arquitetura.clone(),
        partes: vec![Parte { papel: "pesos".into(), caminho: pasta.to_string_lossy().into(), bytes: d.bytes_disco, ..Default::default() }],
        possiveis: habilidades_de_texto(&d.capacidades),
        contexto: d.contexto_max,
        contexto_max: d.contexto_max,
        vram: d.bytes_q8,
        ram: d.bytes_q8,
        ..Default::default()
    };
    Ok(Leitura { formatos: catalogo::formatos(&cfg), ..terminar(a, vec![], None) })
}
