//! Baixar modelos de qualquer função por um caminho só (rpcs `Baixaveis`, `Baixar`, `CancelarBaixar` e a tela): o que há para
//! baixar, a licença de cada um, o aceite e o andamento. Quem baixa de verdade é cada função (texto em `baixar`, fala, voz,
//! imagens, 3D, som): todas continuam de onde pararam, conferem o SHA-256 e olham o espaço em disco antes.
//!
//! O aceite é do motor: sem a versão da licença que vale agora, nada começa. Um agente de IA não aceita por ninguém; quem chama
//! diz de onde veio o aceite, e isso fica guardado em `dados\aceites.json`.

use crate::nivel::{Cabe, Conta, Uso};
use crate::registro::agora_ms;
use crate::saida::Falha;
use crate::voz::MotorDeVoz;
use crate::{Nucleo, cadastro, catalogo, fala, imagens, movimento, som, tresd, video, voz};
use protocolo::externo as ex;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// Como os baixadores começam a frase de disco cheio: daqui sai o motivo `sem_disco`.
const FALTA_ESPACO: &str = "falta espaço no disco";

/// O download de um modelo, como cada função o conta.
#[derive(Clone, Debug, Default)]
pub struct Andamento {
    pub andando: bool,
    pub feitos: u64,
    pub total: u64,
    pub etapa: String,
    pub erro: String,
}

/// O que se pode fazer com o modelo num produto.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UsoComercial {
    Livre,
    ComLimite,
    Proibido,
    Desconhecido,
}

impl UsoComercial {
    pub fn nome(self) -> &'static str {
        match self {
            UsoComercial::Livre => "livre",
            UsoComercial::ComLimite => "com_limite",
            UsoComercial::Proibido => "proibido",
            UsoComercial::Desconhecido => "desconhecido",
        }
    }
}

use UsoComercial::{ComLimite, Desconhecido, Livre, Proibido};

/// Os modelos de texto do catálogo: tamanho dos pesos e licença, conferidos no Hugging Face em 23/12/2026.
struct Texto {
    repositorio: &'static str,
    bytes: u64,
    licenca: &'static str,
    url: &'static str,
    uso: UsoComercial,
    restricao: &'static str,
}

const LIMITE_LLAMA: &str =
    "Uso comercial permitido, mostrando \"Built with Llama\"; acima de 700 milhões de usuários por mês, só com licença da Meta.";
const LIMITE_LFM: &str = "Uso comercial só para quem fatura menos de US$ 10 milhões por ano.";
const URL_LLAMA: &str = "https://www.llama.com/llama3_2/license/";
const URL_GEMMA4: &str = "https://ai.google.dev/gemma/docs/gemma_4_license";
const URL_OPENMDW: &str = "https://openmdw.ai/license/1-1/";
const URL_APACHE: &str = "https://www.apache.org/licenses/LICENSE-2.0";

const fn texto(repositorio: &'static str, bytes: u64, licenca: &'static str, url: &'static str) -> Texto {
    Texto { repositorio, bytes, licenca, url, uso: Livre, restricao: "" }
}

const TEXTOS: &[Texto] = &[
    texto("google/gemma-4-E2B-it", 10_246_621_918, "Apache 2.0", URL_GEMMA4),
    texto("Qwen/Qwen3.5-0.8B", 1_746_942_600, "Apache 2.0", "https://huggingface.co/Qwen/Qwen3.5-0.8B/blob/main/LICENSE"),
    Texto {
        uso: ComLimite,
        restricao: LIMITE_LLAMA,
        ..texto("unsloth/Llama-3.2-1B-Instruct", 2_471_645_608, "Llama 3.2 Community License", URL_LLAMA)
    },
    texto("ibm-granite/granite-4.0-1b", 3_263_538_464, "Apache 2.0", URL_APACHE),
    texto("nvidia/NVIDIA-Nemotron-3.5-Bolt-E2B-BF16", 10_246_637_612, "OpenMDW 1.1", URL_OPENMDW),
    Texto {
        uso: ComLimite,
        restricao: LIMITE_LLAMA,
        ..texto("unsloth/Llama-3.2-3B-Instruct", 6_425_529_048, "Llama 3.2 Community License", URL_LLAMA)
    },
    texto("ibm-granite/granite-4.2-3b", 7_319_517_120, "Apache 2.0", URL_APACHE),
    texto("mistralai/Ministral-3-3B-Instruct-2512-BF16", 7_698_241_056, "Apache 2.0", URL_APACHE),
    texto("Qwen/Qwen3.5-4B", 9_319_828_096, "Apache 2.0", "https://huggingface.co/Qwen/Qwen3.5-4B/blob/main/LICENSE"),
    texto("google/gemma-4-E4B-it", 15_992_595_884, "Apache 2.0", URL_GEMMA4),
    texto("nvidia/NVIDIA-Nemotron-3.5-Bolt-E4B-BF16", 15_992_612_746, "OpenMDW 1.1", URL_OPENMDW),
    texto("Qwen/Qwen3.5-9B", 19_306_310_880, "Apache 2.0", "https://huggingface.co/Qwen/Qwen3.5-9B/blob/main/LICENSE"),
    Texto {
        uso: ComLimite,
        restricao: LIMITE_LFM,
        ..texto("LiquidAI/LFM3-1.7B", 3_457_635_448, "LFM Open License 1.0", "https://huggingface.co/LiquidAI/LFM3-1.7B/blob/main/LICENSE")
    },
    texto("google/gemma-4-E2B-it-qat-mobile-transformers", 2_458_111_846, "Apache 2.0", URL_GEMMA4),
];

/// O que a licença de cada modelo de imagem deixa fazer (docs/IMAGENS.md).
fn uso_da_imagem(id: &str) -> (UsoComercial, &'static str) {
    match id {
        "z-image-turbo" | "qwen-image-2512" | "qwen-image-edit-2511" => (Livre, ""),
        "qwen-image-2.1" | "qwen-image-2.1-turbo" => (Proibido, "Só pesquisa ou avaliação: a licença não permite uso comercial."),
        "pony-v6-xl" => (ComLimite, "Proibido rodar em site ou programa que cobre de algum jeito por isso."),
        "minimax-h3-image" => (
            ComLimite,
            "Comercial até US$ 1 milhão de receita por ano, mostrando o nome. Não vale na União Europeia, no Reino Unido, na Coreia do Sul e nos EUA, nem para as imagens feitas com ele.",
        ),
        "ltx-2.3" => (ComLimite, "Livre, inclusive comercial, abaixo de US$ 10 milhões de receita por ano."),
        _ => (Desconhecido, "Leia a licença antes de um uso comercial."),
    }
}

fn uso_do_3d(m: &tresd::modelos::ModeloLocal) -> (UsoComercial, &'static str) {
    if m.trellis() {
        (
            ComLimite,
            "Uso comercial permitido; a licença do DINOv3 proíbe usos militares, nucleares, de espionagem e de armas, e quem está sob sanções.",
        )
    } else {
        (Livre, "")
    }
}

impl UsoComercial {
    fn ler(nome: &str) -> Self {
        [Livre, ComLimite, Proibido].into_iter().find(|u| u.nome() == nome).unwrap_or(Desconhecido)
    }
}

const A_CONFERIR: &str = "Leia a licença na página do modelo antes de um uso comercial.";

/// O uso de um adicionado: o que a pessoa conferiu, mas nunca mais solto que a licença da família de onde ele vem.
fn uso_do_adicionado(a: &cadastro::Adicionado) -> (UsoComercial, String) {
    let dele = UsoComercial::ler(&a.uso_comercial);
    let (familia, limite) = match a.funcao.as_str() {
        // um SDXL qualquer não herda a licença do Pony
        "imagem" if a.familia != "SDXL" => uso_da_imagem(&a.base),
        "3d" => tresd::modelos::achar(&a.base).map_or((Livre, ""), uso_do_3d),
        _ => (Livre, ""),
    };
    let grau = |u: UsoComercial| [Livre, Desconhecido, ComLimite, Proibido].iter().position(|x| *x == u);
    if grau(familia) > grau(dele) {
        return (familia, limite.into());
    }
    let frase = match dele {
        Livre => "",
        Desconhecido => A_CONFERIR,
        ComLimite => "Uso comercial com limites: leia a licença na página do modelo.",
        Proibido => "Sem uso comercial.",
    };
    (dele, frase.into())
}

/// Muda quando muda o que a pessoa lê: o texto do aceite, os nomes ou os endereços das licenças. Sem aceite, vazio.
fn versao(aceite: &str, licencas: &[(&str, &str)]) -> String {
    if aceite.is_empty() {
        return String::new();
    }
    let mut h = Sha256::new();
    h.update(aceite.as_bytes());
    for (nome, url) in licencas {
        h.update([0]);
        h.update(nome.as_bytes());
        h.update([0]);
        h.update(url.as_bytes());
    }
    h.finalize().iter().take(6).map(|b| format!("{b:02x}")).collect()
}

pub fn versao_da_imagem(m: &imagens::modelos::ModeloImagem) -> String {
    versao(m.aceite, &m.licencas.iter().map(|l| (l.nome, l.url)).collect::<Vec<_>>())
}

pub fn versao_do_video(m: &video::modelos::ModeloVideo) -> String {
    versao(m.aceite, &m.licencas.iter().map(|l| (l.nome, l.url)).collect::<Vec<_>>())
}

pub fn versao_do_3d(m: &tresd::modelos::ModeloLocal) -> String {
    versao(m.aceite, &m.licencas.iter().map(|l| (l.nome, l.url)).collect::<Vec<_>>())
}

// ─── os aceites ──────────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Aceite {
    pub versao: String,
    /// quem mostrou a licença: "painel", "grpc:evengia-editor"…
    pub origem: String,
    pub quando_ms: u64,
}

/// `dados\aceites.json`: `funcao:id` → o aceite.
pub struct Aceites {
    arquivo: PathBuf,
    guardados: Mutex<BTreeMap<String, Aceite>>,
}

impl Aceites {
    /// Na primeira vez, traz os que a tela de imagens guardava: quem já aceitou não é perguntado de novo.
    pub fn abrir(dados: &std::path::Path, antigos_de_imagem: &BTreeMap<String, u64>) -> Self {
        let arquivo = dados.join("aceites.json");
        let guardados = match std::fs::read(&arquivo) {
            Ok(b) => serde_json::from_slice(&b).unwrap_or_default(),
            Err(_) => antigos_de_imagem
                .iter()
                .filter_map(|(id, quando)| {
                    let m = imagens::modelos::achar(id)?;
                    Some((format!("imagem:{id}"), Aceite { versao: versao_da_imagem(m), origem: "painel".into(), quando_ms: *quando }))
                })
                .collect(),
        };
        Self { arquivo, guardados: Mutex::new(guardados) }
    }

    /// Esta versão da licença já foi aceita? Sem versão, não há o que aceitar.
    pub fn vale(&self, funcao: &str, id: &str, versao: &str) -> bool {
        versao.is_empty() || self.guardados.lock().unwrap().get(&format!("{funcao}:{id}")).is_some_and(|a| a.versao == versao)
    }

    fn guardar(&self, funcao: &str, id: &str, versao: &str, origem: &str) -> Result<(), Falha> {
        let mut g = self.guardados.lock().unwrap();
        let mut novo = g.clone();
        novo.insert(format!("{funcao}:{id}"), Aceite { versao: versao.into(), origem: origem.into(), quando_ms: agora_ms() as u64 });
        let tmp = self.arquivo.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(&novo).unwrap_or_default())
            .and_then(|()| std::fs::rename(&tmp, &self.arquivo))
            .map_err(|e| Falha::interna(format!("não deu para guardar o aceite: {e}")))?;
        *g = novo;
        Ok(())
    }

    /// O pedido traz a versão certa, ou ela já foi aceita antes?
    pub fn exigir(&self, b: &ex::Baixavel, aceita: &str, origem: &str) -> Result<(), Falha> {
        if self.vale(&b.funcao, &b.id, &b.versao_licenca) {
            return Ok(());
        }
        if aceita.trim() == b.versao_licenca {
            return self.guardar(&b.funcao, &b.id, &b.versao_licenca, origem);
        }
        let frase = if aceita.trim().is_empty() {
            format!("para baixar o {}, uma pessoa precisa ler e aceitar antes a licença dele: {}", b.nome, b.licenca_url)
        } else {
            format!("a licença do {} mudou desde o aceite: mostre a de agora (versão {}) e peça de novo", b.nome, b.versao_licenca)
        };
        Err(Falha::nova(ex::CodigoErro::PedidoInvalido, frase).com_motivo("licenca_nao_aceita"))
    }
}

/// A frase de um baixador → a falha com o motivo do contrato.
fn falha_do_download(m: String) -> Falha {
    let f = Falha::nova(ex::CodigoErro::Interno, m);
    if f.mensagem.starts_with(FALTA_ESPACO) { f.com_motivo("sem_disco") } else { f }
}

/// O motivo de quem precisa de um programa que não está ao lado do motor.
const SEM_PACOTE: &str = "pacote_ausente";

/// O estado no contrato, a partir do que o baixador conta.
fn estado(pronto: bool, na_fila: bool, a: &Andamento) -> (&'static str, &'static str) {
    match () {
        _ if pronto => ("pronto", ""),
        _ if na_fila => ("na_fila", ""),
        _ if a.andando && ["conferindo", "abrindo"].iter().any(|e| a.etapa.starts_with(e)) => ("conferindo", ""),
        _ if a.andando => ("baixando", ""),
        _ if a.erro.starts_with("cancelado") => ("cancelado", "cancelado"),
        _ if a.erro.starts_with(FALTA_ESPACO) => ("erro", "sem_disco"),
        _ if !a.erro.is_empty() => ("erro", "download"),
        _ => ("ausente", ""),
    }
}

pub fn terminou(b: &ex::Baixavel) -> bool {
    matches!(b.estado.as_str(), "pronto" | "erro" | "cancelado" | "ausente")
}

// ─── a lista ─────────────────────────────────────────────────────────────────────────────────────

fn desconhecida(funcao: &str) -> Falha {
    Falha::nova(ex::CodigoErro::PedidoInvalido, format!("função desconhecida: \"{funcao}\" (use {})", crate::config::FUNCOES.join(", ")))
}

impl Nucleo {
    /// O que dá para baixar para uma função (vazio = todas), com o que já está pronto.
    pub fn baixaveis(&self, funcao: &str) -> Result<ex::ListaBaixaveis, Falha> {
        if !funcao.is_empty() && !crate::config::FUNCOES.contains(&funcao) {
            return Err(desconhecida(funcao));
        }
        let mut modelos = Vec::new();
        for f in crate::config::FUNCOES.into_iter().filter(|f| funcao.is_empty() || *f == funcao) {
            modelos.extend(match f {
                "texto" => self.textos_baixaveis(),
                "transcricao" => self.falas_baixaveis(),
                "voz" => self.vozes_baixaveis(),
                "3d" => self.tresd_baixaveis(),
                "imagem" => self.imagens_baixaveis().into_iter().chain([self.recorte_baixavel()]).collect(),
                "movimento" => self.movimentos_baixaveis(),
                "video" => self.videos_baixaveis(),
                _ => self.sons_baixaveis(f),
            });
        }
        // o disco onde os modelos da função ficam: só os de texto podem estar noutro
        let pasta = if matches!(funcao, "" | "texto") { self.pasta_modelos() } else { self.comp.dados.raiz.clone() };
        let existe = pasta.ancestors().find(|p| p.exists()).map(PathBuf::from).unwrap_or(pasta);
        Ok(ex::ListaBaixaveis { modelos, disco_livre: voz::pacote::espaco_livre(&existe).unwrap_or(0) })
    }

    pub fn baixavel(&self, funcao: &str, id: &str) -> Result<ex::Baixavel, Falha> {
        self.baixaveis(funcao)?.modelos.into_iter().find(|b| b.id == id && (funcao.is_empty() || b.funcao == funcao)).ok_or_else(|| {
            Falha::nova(ex::CodigoErro::ModeloInexistente, format!("não há o que baixar com este nome em {funcao}: \"{id}\""))
        })
    }

    /// Junta o que é igual em todas as funções: estado, erro, aceite e o que a pessoa disse ao adicionar.
    pub(crate) fn completar_baixavel(&self, mut b: ex::Baixavel, pronto: bool, a: &Andamento) -> ex::Baixavel {
        let meu = self.cadastro.achar(&b.funcao, &b.id);
        if let Some(m) = &meu {
            let (uso, restricao) = uso_do_adicionado(m);
            (b.nome, b.descricao, b.recomendado) = (m.nome.clone(), m.descricao(), false);
            (b.licenca, b.licenca_url) = (m.nome_da_licenca().into(), m.licenca_url.clone());
            (b.uso_comercial, b.restricao) = (uso.nome().into(), restricao);
            b.habilidades = m.habilidades.clone();
            b.formato = m.partes.first().map(|p| p.formato.clone()).unwrap_or_default();
            b.formatos = m.partes.iter().take(1).chain(&m.variantes).map(|p| p.formato.clone()).filter(|f| !f.is_empty()).collect();
            b.formatos.sort();
            b.formatos.dedup();
        }
        b.origem = meu.as_ref().map_or("catalogo", |m| m.origem.nome()).into();
        if b.habilidades.is_empty() {
            b.habilidades = vec![if b.funcao == "transcricao" { "audicao".into() } else { b.funcao.clone() }];
        }
        if b.funcao == "texto" {
            // aqui o formato é o da memória: o motor converte ao carregar
            b.formato = match self.config().modelo(&b.id).precisao {
                crate::config::PrecisaoPesos::Original => "bf16".into(),
                p => p.nome().into(),
            };
            b.formatos = crate::config::PrecisaoPesos::disponiveis()
                .into_iter()
                .map(|p| if p == crate::config::PrecisaoPesos::Original { "bf16".into() } else { p.nome().into() })
                .collect();
        }
        // o apontado que sumiu ou mudou não serve, mesmo com o resto pronto
        let quebrado = meu.as_ref().and_then(|m| m.problema()).map(|erro| Andamento { erro, ..Default::default() });
        let pronto = pronto && quebrado.is_none();
        let parado = if pronto || a.andando { None } else { quebrado.or_else(|| self.fila_downloads.parado(&b.funcao, &b.id)) };
        let a = parado.as_ref().unwrap_or(a);
        let (e, motivo) = estado(pronto, !a.andando && self.fila_downloads.espera(&b.funcao, &b.id), a);
        b.estado = e.into();
        b.motivo = motivo.into();
        b.erro = if matches!(e, "erro" | "cancelado") { a.erro.clone() } else { String::new() };
        // o total de quem está baixando é o que ele vai mesmo trazer (o programa já pode estar aqui)
        if a.andando && a.total > 0 {
            b.bytes = a.total;
        }
        b.bytes_baixados = if pronto { b.bytes } else { a.feitos.min(b.bytes.max(a.feitos)) };
        b.licenca_ja_aceita = self.aceites.vale(&b.funcao, &b.id, &b.versao_licenca);
        b
    }

    fn textos_baixaveis(&self) -> Vec<ex::Baixavel> {
        let pasta_modelos = self.pasta_modelos();
        let cfg = self.config();
        let andando = self.downloads.lista();
        let mut nomes: Vec<(String, String, String)> = Vec::new(); // (pasta, repositório, descrição)
        for t in TEXTOS {
            let nome = catalogo::nome_do_repositorio(t.repositorio);
            let nota = crate::recomendados::RECOMENDADOS.iter().find(|r| r.repositorio == t.repositorio).map(|r| r.nota);
            let conhecido = catalogo::CONHECIDOS.iter().find(|c| c.repositorio == t.repositorio).map(|c| c.descricao);
            nomes.push((nome.into(), t.repositorio.into(), nota.or(conhecido).unwrap_or_default().into()));
        }
        // os que vieram da busca do Hugging Face, prontos ou pela metade
        for d in catalogo::listar(&pasta_modelos) {
            if !nomes.iter().any(|n| n.0 == d.nome) {
                nomes.push((d.nome, d.repositorio, d.descricao));
            }
        }
        // e os adicionados que ainda não começaram a baixar
        for m in self.cadastro.lista().into_iter().filter(|m| m.funcao == "texto") {
            if !nomes.iter().any(|n| n.0 == m.id) {
                nomes.push((m.id, m.repositorio, String::new()));
            }
        }
        nomes
            .into_iter()
            .map(|(nome, repositorio, descricao)| {
                let meu = self.cadastro.achar("texto", &nome);
                let t = TEXTOS.iter().find(|t| t.repositorio == repositorio);
                let d = catalogo::ler_pasta(&cadastro::pasta_de_texto(&pasta_modelos, &nome));
                let p = andando.iter().find(|p| p.nome == nome);
                let a = p
                    .map(|p| Andamento {
                        andando: !p.terminado,
                        feitos: p.baixados,
                        total: p.total,
                        etapa: if p.conferindo { "conferindo".into() } else { "baixando".into() },
                        erro: p.erro.clone(),
                    })
                    .unwrap_or_default();
                let na_origem = || catalogo::ler_origem(&pasta_modelos.join(&nome)).and_then(|o| o["bytes_download"].as_u64());
                let bytes = t.map(|t| t.bytes).or_else(na_origem).or(d.as_ref().map(|d| d.bytes_disco)).or(meu.map(|m| m.partes.iter().map(|p| p.bytes).sum())).unwrap_or(0);
                // a memória: medida, ou a estimativa pelo tamanho dos pesos (bf16 no disco, 8 bits na memória)
                let disco = d.clone().unwrap_or_else(|| catalogo::NoDisco {
                    bytes_q8: crate::huggingface::memoria_q8(bytes / 2),
                    ..catalogo::ausente(&nome)
                });
                let mut dispositivo = cfg.modelo(&nome).dispositivo;
                if d.is_none() && !cfg.modelos.contains_key(&nome) {
                    dispositivo = crate::recomendados::dispositivo_recomendado(&nome)
                        .filter(|d| *d == "cpu")
                        .map_or_else(crate::sistema::dispositivo_preferido, String::from);
                }
                let uso = crate::recomendados::uso(
                    &disco,
                    &crate::config::ConfigModelo { dispositivo: dispositivo.clone(), ..cfg.modelo(&nome) },
                    false,
                );
                let visao = d.as_ref().is_some_and(|d| d.capacidades.imagem) || (d.is_none() && repositorio.to_lowercase().contains("gemma-4") && !repositorio.contains("-qat-"));
                let audicao = d.as_ref().is_some_and(|d| d.capacidades.audio);
                let b = ex::Baixavel {
                    funcao: "texto".into(),
                    habilidades: std::iter::once("texto").chain(visao.then_some("visao")).chain(audicao.then_some("audicao")).map(String::from).collect(),
                    id: nome.clone(),
                    nome: crate::recomendados::RECOMENDADOS.iter().find(|r| r.repositorio == repositorio).map_or(nome, |r| r.nome.into()),
                    descricao,
                    bytes,
                    licenca: t.map_or_else(|| "não informada pelo motor: leia na página do modelo".into(), |t| t.licenca.into()),
                    licenca_url: t.map_or_else(|| format!("{}/{repositorio}", crate::huggingface::SITE), |t| t.url.into()),
                    uso_comercial: t.map_or(Desconhecido, |t| t.uso).nome().into(),
                    restricao: t.map_or(A_CONFERIR, |t| t.restricao).into(),
                    uso: Some(uso.no_contrato(Conta::agora(&dispositivo, &Uso::default(), &Uso::default()).cabe(&uso, false))),
                    recomendado: repositorio == catalogo::CONHECIDOS[0].repositorio,
                    ..Default::default()
                };
                self.completar_baixavel(b, d.is_some_and(|d| d.baixado), &a)
            })
            .collect()
    }

    fn falas_baixaveis(&self) -> Vec<ex::Baixavel> {
        let f = &self.comp.fala;
        let conta = Conta::agora("cpu", &Uso::default(), &Uso::default());
        fala::todos()
            .into_iter()
            .enumerate()
            .map(|(i, m)| {
                let b = ex::Baixavel {
                    funcao: "transcricao".into(),
                    id: m.nome.into(),
                    nome: m.nome.into(),
                    descricao: m.descricao.into(),
                    bytes: m.bytes,
                    licenca: "MIT".into(),
                    licenca_url: "https://github.com/openai/whisper/blob/main/LICENSE".into(),
                    uso_comercial: Livre.nome().into(),
                    uso: Some(m.uso.no_contrato(conta.cabe(&m.uso, false))),
                    recomendado: i == 0,
                    ..Default::default()
                };
                self.completar_baixavel(b, f.tem(m.nome), &f.andamento_do_download(m))
            })
            .collect()
    }

    fn vozes_baixaveis(&self) -> Vec<ex::Baixavel> {
        self.comp
            .voz
            .locais()
            .iter()
            .map(|m| {
                let cabe = Conta::agora(&m.dispositivo(), &Uso::default(), &Uso::default()).cabe(&m.uso(), m.carregado());
                let b = ex::Baixavel {
                    funcao: "voz".into(),
                    id: m.nome().into(),
                    nome: m.nome().into(),
                    descricao: m.descricao().into(),
                    bytes: m.bytes_do_download(),
                    licenca: "Apache-2.0".into(),
                    licenca_url: voz::pacote::LICENCAS[0].url.into(),
                    uso_comercial: Livre.nome().into(),
                    uso: Some(m.uso().no_contrato(cabe)),
                    recomendado: m.nome() == voz::local::Q8.nome,
                    ..Default::default()
                };
                self.completar_baixavel(b, m.baixado(), &m.andamento_do_download())
            })
            .collect()
    }

    fn tresd_baixaveis(&self) -> Vec<ex::Baixavel> {
        let t = &self.comp.tresd;
        let maior = crate::sistema::placas().into_iter().max_by_key(|p| p.vram_total);
        // do mais leve ao mais pesado, e os da pessoa no fim
        let mut todos = tresd::modelos::todos();
        todos.sort_by_key(|m| m.id != m.base);
        todos
            .into_iter()
            .map(|m| {
                let uso = Uso { vram: m.pico.vram, ram: m.pico.ram, medido: true };
                let onde = maior.as_ref().map_or_else(|| "cpu".into(), |p| format!("gpu:{}", p.indice));
                let cabe = if maior.is_none() && !m.cpu {
                    Cabe::Nao
                } else {
                    Conta::agora(&onde, &Uso::default(), &Uso::default()).cabe(&uso, false)
                };
                let (comercial, restricao) = uso_do_3d(m);
                // a que pede o aceite, quando há uma
                let l = m.licencas.iter().find(|l| !m.aceite.is_empty() && l.nome.contains("DINOv3")).unwrap_or(&m.licencas[0]);
                let b = ex::Baixavel {
                    funcao: "3d".into(),
                    id: m.id.into(),
                    nome: m.nome.into(),
                    descricao: m.descricao.into(),
                    bytes: t.bytes_do_download(m),
                    licenca: m
                        .licencas
                        .iter()
                        .map(|l| l.nome)
                        .fold(Vec::new(), |mut v: Vec<&str>, n| {
                            if !v.contains(&n) {
                                v.push(n);
                            }
                            v
                        })
                        .join(" + "),
                    licenca_url: l.url.into(),
                    versao_licenca: versao_do_3d(m),
                    uso_comercial: comercial.nome().into(),
                    restricao: restricao.into(),
                    uso: Some(uso.no_contrato(cabe)),
                    recomendado: m.id == tresd::modelos::TRELLIS_512,
                    ..Default::default()
                };
                self.completar_baixavel(b, t.modelo_baixado(m), &t.andamento_do_download(m))
            })
            .collect()
    }

    /// O recorte de fundo: tudo MIT, menos as bibliotecas CUDA da NVIDIA, que têm um EULA próprio. Nada do DINOv3.
    fn recorte_baixavel(&self) -> ex::Baixavel {
        let (t, m) = (&self.comp.tresd, &tresd::modelos::RECORTE_DE_FUNDO);
        let uso = Uso { vram: m.pico.vram, ram: m.pico.ram, medido: false };
        let cabe = match crate::sistema::placas().into_iter().max_by_key(|p| p.vram_total) {
            Some(p) => Conta::agora(&format!("gpu:{}", p.indice), &Uso::default(), &Uso::default()).cabe(&uso, false),
            None => Cabe::Nao,
        };
        let b = ex::Baixavel {
            funcao: "imagem".into(),
            habilidades: vec!["imagem".into(), "video_troca".into()],
            id: m.id.into(),
            nome: m.nome.into(),
            descricao: m.descricao.into(),
            bytes: t.bytes_do_download(m),
            licenca: "MIT + NVIDIA CUDA EULA".into(),
            licenca_url: m.licencas[0].url.into(),
            uso_comercial: Livre.nome().into(),
            uso: Some(uso.no_contrato(cabe)),
            ..Default::default()
        };
        self.completar_baixavel(b, t.recorte_pronto(), &t.andamento_do_download(m))
    }

    fn imagens_baixaveis(&self) -> Vec<ex::Baixavel> {
        let i = &self.comp.imagens;
        imagens::modelos::todos()
            .into_iter()
            .enumerate()
            .map(|(n, m)| {
                let (comercial, restricao) = uso_da_imagem(m.id);
                let b = ex::Baixavel {
                    funcao: "imagem".into(),
                    id: m.id.into(),
                    nome: m.nome.into(),
                    descricao: m.descricao.into(),
                    bytes: m.bytes() + imagens::modelos::BYTES_DO_PROGRAMA,
                    licenca: format!("{}: {}", m.licencas[0].nome, m.resumo_licenca),
                    licenca_url: m.licencas[0].url.into(),
                    versao_licenca: versao_da_imagem(m),
                    uso_comercial: comercial.nome().into(),
                    restricao: restricao.into(),
                    uso: Some(m.uso.no_contrato(imagens::Imagens::cabe(m))),
                    recomendado: n == 0,
                    ..Default::default()
                };
                self.completar_baixavel(b, i.modelo_baixado(m), &i.andamento_do_download(m))
            })
            .collect()
    }

    fn sons_baixaveis(&self, funcao: &str) -> Vec<ex::Baixavel> {
        let Some(tipo) = som::Tipo::ler(funcao) else { return Vec::new() };
        let s = &self.comp.som;
        som::modelos::todos()
            .into_iter()
            .filter(|m| m.faz(tipo))
            .enumerate()
            .map(|(n, m)| {
                let b = ex::Baixavel {
                    funcao: funcao.into(),
                    id: m.id.into(),
                    nome: m.nome.into(),
                    descricao: m.descricao.into(),
                    bytes: som::Som::bytes(m),
                    licenca: format!("{}: {}", m.licencas[0].nome, m.resumo_licenca),
                    licenca_url: m.licencas[0].url.into(),
                    uso_comercial: Livre.nome().into(),
                    uso: Some(m.uso.no_contrato(som::Som::cabe(m))),
                    recomendado: n == 0,
                    ..Default::default()
                };
                self.completar_baixavel(b, s.modelo_baixado(m), &s.andamento_do_download(m))
            })
            .collect()
    }

    /// O vídeo para animação (docs/ANIMACAO.md): o BlazePose, livre, e o GEM-X, opcional.
    fn movimentos_baixaveis(&self) -> Vec<ex::Baixavel> {
        let s = &self.comp.movimento;
        movimento::modelos::MODELOS
            .iter()
            .enumerate()
            .map(|(n, m)| {
                let b = ex::Baixavel {
                    funcao: "movimento".into(),
                    id: m.id.into(),
                    nome: m.nome.into(),
                    descricao: format!("{} {}", m.descricao, m.limites).trim().into(),
                    bytes: movimento::Movimento::bytes(m),
                    licenca: m.licencas.iter().map(|l| l.nome).filter(|n| m.livre() || *n != "Apache-2.0").collect::<Vec<_>>().join(" + "),
                    licenca_url: m.licencas[0].url.into(),
                    uso_comercial: if m.livre() { Livre } else { ComLimite }.nome().into(),
                    restricao: if m.livre() { String::new() } else { format!("{} Os textos: {}.", m.aceite, m.licencas.iter().map(|l| l.url).collect::<Vec<_>>().join(" ")) },
                    versao_licenca: versao(m.aceite, &m.licencas.iter().map(|l| (l.nome, l.url)).collect::<Vec<_>>()),
                    uso: Some(m.uso.no_contrato(movimento::Movimento::cabe(m))),
                    recomendado: n == 0,
                    ..Default::default()
                };
                let mut b = self.completar_baixavel(b, s.modelo_baixado(m), &s.andamento_do_download(m));
                if b.estado != "pronto" && !s.tem_programa(m) {
                    (b.erro, b.motivo) = (movimento::modelos::SEM_PACOTE.into(), SEM_PACOTE.into());
                }
                b
            })
            .collect()
    }

    fn videos_baixaveis(&self) -> Vec<ex::Baixavel> {
        use video::Modo;
        let v = &self.comp.video;
        video::modelos::MODELOS
            .iter()
            .enumerate()
            .map(|(n, m)| {
                // o único que não é livre é o LTX-2.3, com a licença que ele já tem nas imagens
                let (comercial, restricao) = if m.aceite.is_empty() { (Livre, "") } else { uso_da_imagem(m.id) };
                let faz = [
                    ("video", m.faz(Modo::Texto) || m.faz(Modo::Imagem)),
                    ("video_edicao", m.faz(Modo::Editar)),
                    ("video_troca", m.faz(Modo::TrocarPessoa)),
                    ("video_quadros", m.faz(Modo::AumentarQuadros)),
                ];
                let b = ex::Baixavel {
                    funcao: "video".into(),
                    habilidades: faz.into_iter().filter(|h| h.1).map(|h| h.0.into()).collect(),
                    id: m.id.into(),
                    nome: m.nome.into(),
                    descricao: m.descricao.into(),
                    bytes: m.bytes(),
                    licenca: format!("{}: {}", m.licencas[0].nome, m.resumo_licenca),
                    licenca_url: m.licencas[0].url.into(),
                    versao_licenca: versao_do_video(m),
                    uso_comercial: comercial.nome().into(),
                    restricao: restricao.into(),
                    uso: Some(m.uso.no_contrato(video::Video::cabe(m))),
                    recomendado: n == 0,
                    ..Default::default()
                };
                self.completar_baixavel(b, v.modelo_baixado(m), &v.andamento_do_download(m))
            })
            .collect()
    }

    // ─── baixar ──────────────────────────────────────────────────────────────────────────────────

    /// Confere o aceite e começa (ou continua) o download. `aceita`: a versão da licença que a pessoa leu. Volta na hora.
    pub fn baixar_modelo_de(self: &Arc<Self>, funcao: &str, id: &str, aceita: &str, origem: &str) -> Result<ex::Baixavel, Falha> {
        if funcao.is_empty() {
            return Err(desconhecida(funcao));
        }
        let b = self.baixavel(funcao, id)?;
        if b.estado == "pronto" || matches!(b.estado.as_str(), "baixando" | "conferindo" | "na_fila") {
            return Ok(b);
        }
        if b.motivo == SEM_PACOTE {
            return Err(Falha::nova(ex::CodigoErro::ModeloIndisponivel, b.erro).com_motivo(SEM_PACOTE));
        }
        self.aceites.exigir(&b, aceita, origem)?;
        self.comp.registro.publicar(
            json!({ "tipo": "download", "acao": "pedido", "funcao": funcao, "modelo": id, "origem": origem, "licenca": b.versao_licenca }),
        );
        if let Some(e) = self.cadastro.achar(funcao, id).and_then(|m| m.problema()) {
            return Err(Falha::nova(ex::CodigoErro::PedidoInvalido, e));
        }
        self.recusa_da_fila(funcao, id);
        self.fila_downloads.entrar(funcao, id);
        self.tocar_a_fila();
        self.baixavel(funcao, id)
    }

    /// Começa de verdade: só a fila chama.
    pub(crate) fn comecar_download(self: &Arc<Self>, funcao: &str, id: &str) -> Result<(), Falha> {
        // um adicionado que ainda não tem pasta: o repositório está no cadastro
        let do_cadastro = || self.cadastro.achar(funcao, id).filter(|m| !m.local() && catalogo::ler_origem(&self.pasta_modelos().join(id)).is_none());
        let r = match funcao {
            "texto" if do_cadastro().is_some() => self.baixar_do_hf(&do_cadastro().map(|m| m.repositorio).unwrap_or_default()).map(|_| ()),
            "texto" => match TEXTOS.iter().find(|t| {
                catalogo::nome_do_repositorio(t.repositorio) == id && catalogo::ler_origem(&self.pasta_modelos().join(id)).is_none()
            }) {
                // confere antes no Hugging Face se o motor roda o modelo, e fixa a revisão
                Some(t) => self.baixar_do_hf(t.repositorio).map(|_| ()),
                None => self.baixar_pelo_nome(id),
            },
            "transcricao" => return self.comp.fala.baixar(id),
            "voz" => self.comp.voz.local(id).and_then(|m| m.baixar()),
            // o aceite já foi conferido
            "imagem" if id == tresd::modelos::RECORTADOR => self.comp.tresd.baixar_modelo(id, true),
            "imagem" => self.comp.imagens.baixar_modelo(id, true),
            "3d" => self.comp.tresd.baixar_modelo(id, true),
            "musica" | "efeito" => self.comp.som.baixar_modelo(id),
            "movimento" => self.comp.movimento.baixar_modelo(id),
            "video" => self.comp.video.baixar_modelo(id),
            _ => return Err(desconhecida(funcao)),
        };
        r.map_err(falha_do_download)
    }

    /// Este modelo espera a vez na fila?
    pub fn espera_para_baixar(&self, funcao: &str, id: &str) -> bool {
        self.fila_downloads.espera(funcao, id)
    }

    /// Por que um download que esperava na fila não começou (uma vez: quem lê, tira).
    pub fn recusa_da_fila(&self, funcao: &str, id: &str) -> Option<Falha> {
        self.recusados.lock().unwrap().remove(&format!("{funcao}:{id}"))
    }

    /// Para o download e o tira da fila; o que já veio fica para continuar depois. `Err` = não há o que parar.
    pub fn cancelar_baixar(&self, funcao: &str, id: &str) -> Result<(), Falha> {
        let b = self.baixavel(funcao, id)?;
        let na_fila = self.fila_downloads.sair(funcao, id).is_some();
        if !matches!(b.estado.as_str(), "baixando" | "conferindo") {
            if na_fila {
                return Ok(());
            }
            return Err(Falha::nova(ex::CodigoErro::ModeloInexistente, format!("o {} não está baixando", b.nome)));
        }
        self.parar_download(funcao, id);
        Ok(())
    }

    /// Está pronto? E como vai o download? `None` = este modelo não existe.
    pub(crate) fn andamento_de(&self, funcao: &str, id: &str) -> Option<(bool, Andamento)> {
        let b = self.baixavel(funcao, id).ok()?;
        // pelo estado do contrato, que vale para qualquer função; o "na fila" e o "pausado" são da própria fila, não do download
        let andando = matches!(b.estado.as_str(), "baixando" | "conferindo");
        let erro = if matches!(b.estado.as_str(), "erro" | "cancelado") { b.erro } else { String::new() };
        Some((b.estado == "pronto", Andamento { andando, feitos: b.bytes_baixados, total: b.bytes, etapa: String::new(), erro }))
    }

    /// Pede para a função parar; ela para sozinha daqui a pouco.
    pub(crate) fn parar_download(&self, funcao: &str, id: &str) {
        match funcao {
            "texto" => {
                self.downloads.cancelar(id);
            }
            "transcricao" => self.comp.fala.cancelar_download(id),
            "voz" => {
                if let Ok(m) = self.comp.voz.local(id) {
                    m.cancelar_download();
                }
            }
            "imagem" if id == tresd::modelos::RECORTADOR => self.comp.tresd.cancelar_download_modelo(id),
            "imagem" => self.comp.imagens.cancelar_download(id),
            "3d" => self.comp.tresd.cancelar_download_modelo(id),
            "movimento" => self.comp.movimento.cancelar_download(id),
            "video" => self.comp.video.cancelar_download(id),
            _ => self.comp.som.cancelar_download(id),
        }
    }
}

/// As páginas de licença que a lista mostra e o programa pode abrir.
pub fn pagina_de_licenca(url: &str) -> bool {
    TEXTOS.iter().any(|t| t.url == url)
        || url == "https://github.com/openai/whisper/blob/main/LICENSE"
        || voz::pacote::LICENCAS.iter().any(|l| l.url == url)
        || som::modelos::todos().iter().any(|m| m.licencas.iter().any(|l| l.url == url))
        || movimento::modelos::MODELOS.iter().any(|m| m.licencas.iter().any(|l| l.url == url))
        || video::modelos::MODELOS.iter().any(|m| m.licencas.iter().any(|l| l.url == url))
        || tresd::modelos::RECORTE_DE_FUNDO.licencas.iter().any(|l| l.url == url)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn pasta(nome: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("motor-baixaveis-{nome}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    fn baixavel(id: &str, versao: &str) -> ex::Baixavel {
        ex::Baixavel { funcao: "imagem".into(), id: id.into(), nome: id.into(), versao_licenca: versao.into(), ..Default::default() }
    }

    #[test]
    fn todo_modelo_do_catalogo_tem_o_uso_comercial_informado() {
        for m in imagens::modelos::MODELOS {
            let (u, r) = uso_da_imagem(m.id);
            assert_ne!(u, Desconhecido, "{}", m.id);
            assert_eq!(u == Livre, r.is_empty() && m.aceite.is_empty(), "{}", m.id);
        }
        for r in crate::recomendados::RECOMENDADOS {
            assert!(TEXTOS.iter().any(|t| t.repositorio == r.repositorio), "{}", r.repositorio);
        }
        for c in catalogo::CONHECIDOS {
            assert!(TEXTOS.iter().any(|t| t.repositorio == c.repositorio), "{}", c.repositorio);
        }
        for t in TEXTOS {
            assert!(t.bytes > 1 << 30 && t.url.starts_with("https://") && (t.uso == Livre) == t.restricao.is_empty(), "{}", t.repositorio);
        }
    }

    #[test]
    fn a_versao_muda_com_o_texto_ou_com_a_licenca() {
        let a = versao("leia", &[("MIT", "https://a")]);
        assert_eq!(a.len(), 12);
        assert_eq!(a, versao("leia", &[("MIT", "https://a")]));
        assert_ne!(a, versao("leia de novo", &[("MIT", "https://a")]));
        assert_ne!(a, versao("leia", &[("MIT", "https://b")]));
        assert!(versao("", &[("MIT", "https://a")]).is_empty(), "sem aceite, não há versão");
    }

    #[test]
    fn sem_o_aceite_da_versao_de_agora_nada_comeca() {
        let dir = pasta("aceite");
        let a = Aceites::abrir(&dir, &BTreeMap::new());
        let b = baixavel("pony-v6-xl", "abc");
        for dada in ["", "outra"] {
            let f = a.exigir(&b, dada, "teste").unwrap_err();
            assert_eq!((f.motivo.as_str(), f.status().code()), ("licenca_nao_aceita", tonic::Code::FailedPrecondition));
        }
        a.exigir(&b, "abc", "grpc:evengia-editor").unwrap();
        // fica guardado, com a origem, e vale ao reabrir
        let de_novo = Aceites::abrir(&dir, &BTreeMap::new());
        de_novo.exigir(&b, "", "teste").unwrap();
        assert_eq!(de_novo.guardados.lock().unwrap()["imagem:pony-v6-xl"].origem, "grpc:evengia-editor");
        // o texto mudou: pede outra vez
        assert!(de_novo.exigir(&baixavel("pony-v6-xl", "nova"), "abc", "teste").is_err());
        // licença livre não pergunta
        a.exigir(&baixavel("z-image-turbo", ""), "", "teste").unwrap();
    }

    #[test]
    fn os_aceites_antigos_da_tela_de_imagens_continuam_valendo() {
        let dir = pasta("antigos");
        let a = Aceites::abrir(&dir, &BTreeMap::from([("ltx-2.3".to_string(), 5u64), ("sumiu".to_string(), 6)]));
        let m = imagens::modelos::achar("ltx-2.3").unwrap();
        assert!(a.vale("imagem", "ltx-2.3", &versao_da_imagem(m)));
        assert!(!a.vale("imagem", "pony-v6-xl", &versao_da_imagem(imagens::modelos::achar("pony-v6-xl").unwrap())));
    }

    #[test]
    fn o_estado_e_o_motivo_no_contrato() {
        let a = |andando, etapa: &str, erro: &str| Andamento { andando, etapa: etapa.into(), erro: erro.into(), ..Default::default() };
        assert_eq!(estado(true, false, &a(false, "", "x")).0, "pronto");
        assert_eq!(estado(false, true, &a(false, "", "")).0, "na_fila");
        assert_eq!(estado(false, false, &a(true, "conferindo ae.safetensors", "")).0, "conferindo");
        assert_eq!(estado(false, false, &a(true, "baixando", "")).0, "baixando");
        assert_eq!(estado(false, false, &a(false, "", "cancelado: baixar de novo continua daqui")), ("cancelado", "cancelado"));
        assert_eq!(estado(false, false, &a(false, "", "falta espaço no disco: …")), ("erro", "sem_disco"));
        assert_eq!(estado(false, false, &a(false, "", "")).0, "ausente");
        let f = falha_do_download("falta espaço no disco: precisa de 5 GB".into());
        assert_eq!((f.motivo.as_str(), f.status().code()), ("sem_disco", tonic::Code::ResourceExhausted));
    }
}
