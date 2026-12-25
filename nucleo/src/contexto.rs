//! Um modelo carregado: pesos, onde as contas rodam, tokenizador, template e os tokens que marcam
//! raciocínio e chamada de ferramenta. Mora na thread do executor da instância — só ela o toca.

use crate::catalogo::{self, Capacidades};
use anyhow::{Context as _, Result, anyhow};
use motor::comum::{Calculo, ModeloLLM};
use motor::template::Template;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use tokenizers::Tokenizer;

/// Como o modelo marca o raciocínio e as chamadas de ferramenta (pelos tokens especiais do vocabulário).
#[derive(Clone, Debug, Default)]
pub struct Marcadores {
    pub pensar_abre: Option<u32>,
    pub pensar_fecha: Option<u32>,
    /// Gemma 4: `<|channel>thought\n…<channel|>` — o nome do canal (até o `\n`) não é texto do raciocínio.
    pub pensar_com_canal: bool,
    pub ferramenta_abre: Option<u32>,
    pub ferramenta_fecha: Option<u32>,
    /// O template escreve a chamada em XML (`<function=NOME>…</function>`, Qwen 3.5, Granite 4.2, Tucano 3) e o
    /// modelo pode escrevê-la sem o `<tool_call>` em volta (o Tucano 3 4B faz isso): a resposta também é lida
    /// como a do Llama — inteira, no fim, se for só o XML (`ferramentas::chamadas_em_texto`).
    pub chamada_xml_solta: bool,
}

pub struct Contexto {
    pub nome: String,
    pub pasta: PathBuf,
    pub arquitetura: String,
    pub modelo: Box<dyn ModeloLLM>,
    pub calc: Box<dyn Calculo + Send>,
    pub dispositivo: String,
    pub tok: Tokenizer,
    pub fim: Vec<u32>,
    pub template: Template,
    pub tipos: Vec<String>,
    pub marcadores: Marcadores,
    /// tokens especiais (não viram texto da resposta)
    pub especiais: HashSet<u32>,
    pub capacidades: Capacidades,
    pub contexto_max: u32,
    pub precisao: crate::config::PrecisaoPesos,
    /// o analisador do vocabulário para a restrição a JSON: montado em segundo plano logo depois da carga (leva
    /// ~2 s para 262 mil tokens); um pedido com esquema que chegue antes espera ele terminar
    restricao: std::sync::Arc<std::sync::OnceLock<std::result::Result<std::sync::Arc<llguidance::ParserFactory>, String>>>,
    /// imagens já codificadas pela torre de visão (identidade → vetores), as mais recentes no fim
    pub cache_visao: std::sync::Mutex<std::collections::VecDeque<(u64, std::sync::Arc<Vec<f32>>)>>,
}

impl Contexto {
    /// Lê o modelo da pasta (pesos no formato `precisao`) e prepara as contas em `dispositivo` (`cpu`, `gpu:N`).
    pub fn carregar(pasta: &Path, dispositivo: &str, precisao: crate::config::PrecisaoPesos) -> Result<Self> {
        Self::carregar_com(pasta, dispositivo, precisao, false)
    }

    /// `tabela_no_disco`: a tabela por camada (Gemma 4) é lida do disco, sem ocupar a RAM.
    pub fn carregar_com(pasta: &Path, dispositivo: &str, precisao: crate::config::PrecisaoPesos, tabela_no_disco: bool) -> Result<Self> {
        let disco = catalogo::ler_pasta(pasta).ok_or_else(|| anyhow!("{} não é um modelo suportado", pasta.display()))?;
        let ler = if tabela_no_disco { motor::carregar_com_tabela_no_disco } else { motor::carregar_com };
        let modelo = ler(pasta, precisao.motor()).with_context(|| format!("carregando {}", disco.nome))?;
        let (_, calc) = motor::dispositivo(Some(dispositivo))?;
        let tok = motor::tokenizador(pasta)?;
        let fim = motor::tokens_de_fim(pasta, &tok);
        let template = Template::carregar(pasta)?;
        let tipos = modelo.tipos_camadas();
        let id = |t: &str| tok.token_to_id(t);
        let marcadores = if let (Some(a), Some(f)) = (id("<|channel>"), id("<channel|>")) {
            Marcadores {
                pensar_abre: Some(a),
                pensar_fecha: Some(f),
                pensar_com_canal: true,
                ferramenta_abre: id("<|tool_call>"),
                ferramenta_fecha: id("<tool_call|>"),
                chamada_xml_solta: false,
            }
        } else {
            Marcadores {
                pensar_abre: id("<think>"),
                pensar_fecha: id("</think>"),
                pensar_com_canal: false,
                // `<tool_call>…</tool_call>` (Qwen, Granite — o Granite 4.2 também tem `[TOOL_CALLS]`, mas o template
                // usa o outro); senão `[TOOL_CALLS]nome[ARGS]{…}` (Ministral), que não tem marcador de fechamento.
                // O Llama 3 não tem nenhum: a chamada vem em JSON no texto (`Fluxo::chamada_em_texto`).
                ferramenta_abre: id("<tool_call>").or_else(|| id("[TOOL_CALLS]")),
                ferramenta_fecha: id("<tool_call>").and_then(|_| id("</tool_call>")),
                chamada_xml_solta: catalogo::fonte_do_template(pasta).is_some_and(|f| f.contains("<function=")),
            }
        };
        let especiais: HashSet<u32> = tok.get_added_tokens_decoder().iter().filter(|(_, t)| t.special).map(|(i, _)| *i).collect();
        Ok(Self {
            nome: disco.nome,
            pasta: pasta.to_path_buf(),
            arquitetura: disco.arquitetura,
            modelo,
            calc,
            dispositivo: dispositivo.to_string(),
            tok,
            fim,
            template,
            tipos,
            marcadores,
            especiais,
            capacidades: disco.capacidades,
            contexto_max: disco.contexto_max,
            precisao,
            cache_visao: Default::default(),
            restricao: Default::default(),
        })
    }

    /// Texto de um token, para os eventos de depuração.
    /// O analisador da restrição a JSON (montado uma vez).
    pub fn fabrica_restricao(&self) -> Result<std::sync::Arc<llguidance::ParserFactory>> {
        self.restricao.get_or_init(|| crate::restricao::fabrica(&self.pasta, &self.fim).map_err(|e| format!("{e:#}"))).clone().map_err(|e| anyhow!(e))
    }

    /// Começa a montar o analisador da restrição a JSON em segundo plano.
    pub fn preparar_restricao(&self) {
        let (cel, pasta, fim) = (self.restricao.clone(), self.pasta.clone(), self.fim.clone());
        let _ = std::thread::Builder::new().name("restricao-json".into()).spawn(move || {
            cel.get_or_init(|| crate::restricao::fabrica(&pasta, &fim).map_err(|e| format!("{e:#}")));
        });
    }

    pub fn texto_token(&self, id: u32) -> String {
        self.tok.decode(&[id], false).unwrap_or_default()
    }

    /// Ids de um texto (o template já traz os tokens especiais escritos: não acrescenta nada).
    pub fn tokenizar(&self, texto: &str) -> Result<Vec<u32>> {
        Ok(self.tok.encode(texto, false).map_err(|e| anyhow!("tokenização: {e}"))?.get_ids().to_vec())
    }
}
