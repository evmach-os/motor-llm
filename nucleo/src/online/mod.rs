//! Modelos ONLINE: os mesmos pedidos do motor (sessões, streaming, imagem, JSON por esquema, ferramentas,
//! raciocínio) atendidos por uma API externa — Anthropic, OpenAI, xAI, NVIDIA, Google, DeepSeek, MiniMax, Z.ai e
//! OpenRouter. O nome de um modelo online é `provedor:modelo` (ex.: `anthropic:claude-sonnet-5-5`).
//!
//! Regra central (aqui, no núcleo — não só na tela): **sem o consentimento aceito, nada vai para fora**. Modelos
//! online não aparecem na lista, não viram padrão e todo pedido a um deles falha com `CONSENTIMENTO_ONLINE`
//! (`FAILED_PRECONDITION` no gRPC). O aceite é único e global, guardado com data e hora em `dados\online.json`, e
//! revogável. As chaves ficam em `dados\online\<provedor>.chave`, criptografadas pelo Windows (DPAPI) para o
//! usuário atual, e nunca vão para o registro, para a tela (só mascaradas) nem para os clientes gRPC.
//!
//! ```text
//! online::Online ── consentimento + URLs + modelos adicionados (online.json) + chaves (DPAPI)
//!   provedores.rs ── o que cada API aceita        http.rs ── SSE numa thread, repetição, erros, limpeza da chave
//!   formato.rs    ── pedido e fluxo de cada família (Anthropic Messages | Chat Completions)
//!   gerar.rs      ── uma geração: sessão → pedido → deltas → Fim (com tokens, tempos e custo)
//!   chamadas.rs   ── a depuração: cada chamada gravada (linha do tempo, cabeçalhos, eventos), com retenção
//!   tempos.rs     ── DNS, TCP e TLS            segredos.rs ── tira as chaves de tudo o que se mostra ou grava
//! ```

pub mod chamadas;
#[doc(hidden)]
pub mod falso;
pub mod formato;
pub mod gerar;
pub mod http;
pub mod provedores;
pub mod segredos;
pub mod tempos;
#[cfg(test)]
mod testes;

use crate::catalogo::Capacidades;
use crate::registro::agora_ms;
use crate::saida::Falha;
use protocolo::externo as ex;
use provedores::{Familia, Provedor, provedor};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, RwLock};
use std::time::{Duration, Instant};

/// O dispositivo de uma instância online (a chave dela é `provedor:modelo@online`).
pub const DISPOSITIVO: &str = "online";

/// A versão do texto do aceite. O aceite vale até ser revogado: texto novo não pede outro, só vira um aviso na tela
/// ([`Online::texto_mudou`]).
///
/// 1: modelos de conversa · 2: também os modelos 3D (prompt, imagens e malhas para Tripo, Meshy e fal.ai).
/// 3: diz que a fala captada pelo microfone ou pelo jogo vai como texto. 4: o texto das falas que viram voz por API.
pub const VERSAO_TEXTO: u32 = 4;

pub const TITULO: &str = "Usar modelos online: os dados saem deste computador";

/// O texto do aceite, igual na tela do motor e no Studio do modbridge (que o recebe pelo rpc `Online`).
pub const TEXTO: &str = "Os modelos online não rodam nesta máquina: cada pedido a um deles é enviado pela internet para o provedor escolhido (Anthropic, OpenAI, xAI, NVIDIA, Google, DeepSeek, MiniMax, Z.ai ou OpenRouter — e, no OpenRouter, também para o provedor que ele escolher). O mesmo vale para gerar modelos 3D por API (Tripo, Meshy ou fal.ai) e para transformar texto em voz por API (ElevenLabs, Google ou Microsoft Azure).

O que é enviado aos modelos de conversa: tudo o que o pedido leva — as mensagens e o system prompt, as imagens e os prints do jogo, o contexto do jogo que o programa juntar à conversa, a descrição das ferramentas e os resultados delas. A conversa inteira de uma sessão vai de novo a cada pedido.

Escuta: se você ligar a escuta do microfone ou do som do jogo num programa que usa o motor, a transcrição é feita neste computador e o áudio não é enviado. Mas o TEXTO do que foi dito entra na conversa e, com um modelo online, vai para o provedor. No som do jogo podem aparecer falas de outras pessoas (partidas em grupo).

O que é enviado para gerar voz: o TEXTO de cada fala (o que a personagem vai dizer, inclusive nomes e trechos da conversa que aparecerem nela), qual voz usar e a emoção pedida. O provedor pode guardar o texto e o áudio gerado no histórico da sua conta. As gravações de referência das suas vozes ficam neste computador e não são enviadas.

O que é enviado para gerar 3D: a descrição que você escrever, as IMAGENS que você escolher (sem os metadados da foto) e, na texturização, o modelo 3D inteiro. Não envie imagens de pessoas nem material de terceiros sem ter o direito: elas ficam nos servidores do provedor pelo prazo dele, e alguns podem usá-las em treino.

O provedor trata esses dados pela política de privacidade e pelos termos dele (que podem incluir guardar os pedidos por um tempo). O motor não tem controle sobre isso. Não envie o que não pode sair do computador.

Os custos são seus: cada pedido (e cada modelo 3D ou fala) é cobrado na sua conta do provedor, pela chave que você configurar. O motor mostra uma estimativa quando sabe o preço, mas quem cobra é o provedor.

Os modelos locais continuam funcionando sem nada disso, inclusive o 3D e a voz locais. Você pode revogar este aceite a qualquer momento em Modelos › Online: os modelos online param na hora e quem usa um deles como padrão volta para o modelo local.";

/// Um modelo online já resolvido.
#[derive(Clone, Debug)]
pub struct Alvo {
    pub provedor: &'static Provedor,
    /// o nome no provedor (sem o prefixo)
    pub modelo: String,
}

impl Alvo {
    pub fn id(&self) -> String {
        format!("{}:{}", self.provedor.id, self.modelo)
    }
}

/// O nome parece de um modelo online? (as pastas dos modelos locais nunca têm `:`)
pub fn parece_online(nome: &str) -> bool {
    nome.contains(':')
}

/// `provedor:modelo` → o alvo. Erro claro para provedor desconhecido ou modelo vazio.
pub fn separar(nome: &str) -> Result<Alvo, Falha> {
    let (p, m) = nome
        .split_once(':')
        .ok_or_else(|| Falha::nova(ex::CodigoErro::ModeloInexistente, format!("\"{nome}\" não é um modelo online (provedor:modelo)")))?;
    let provedor = provedor(p.trim()).ok_or_else(|| {
        Falha::nova(
            ex::CodigoErro::ModeloInexistente,
            format!(
                "provedor online desconhecido: \"{p}\" (use {})",
                provedores::PROVEDORES.iter().map(|p| p.id).collect::<Vec<_>>().join(", ")
            ),
        )
    })?;
    let modelo = m.trim();
    if modelo.is_empty() || modelo.len() > 200 || modelo.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(Falha::nova(ex::CodigoErro::ModeloInexistente, format!("nome de modelo inválido: \"{nome}\"")));
    }
    Ok(Alvo { provedor, modelo: modelo.to_string() })
}

/// O aceite gravado.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Aceite {
    pub aceito_em_ms: u64,
    pub versao_texto: u32,
    /// "painel" | "grpc:<cliente>"
    pub origem: String,
}

/// `dados\online.json`: tudo o que é online, menos as chaves.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ArquivoOnline {
    pub consentimento: Option<Aceite>,
    pub revogado_em_ms: u64,
    /// URL base trocada por provedor (proxy, OpenRouter próprio, região); ausente = a padrão
    pub urls: BTreeMap<String, String>,
    /// os modelos online que o usuário adicionou (aparecem na lista e na Conversa)
    pub modelos: Vec<String>,
    /// o que a depuração das chamadas guarda e por quanto tempo
    pub depuracao: chamadas::Retencao,
}

/// Um modelo listado pelo provedor (`GET /models`).
#[derive(Clone, Debug, Serialize)]
pub struct ModeloListado {
    pub id: String,
    pub nome: String,
    /// aceita imagem (`None` = o provedor não diz)
    pub imagem: Option<bool>,
    /// US$ por milhão de tokens (entrada, saída); 0 = não informado
    pub preco: (f64, f64),
    pub contexto: u64,
}

type CacheLista = HashMap<String, (Instant, Vec<ModeloListado>)>;

pub struct Online {
    pasta: PathBuf,
    estado: RwLock<ArquivoOnline>,
    /// as chaves já abertas (a DPAPI custa alguns ms; a tela consulta a cada segundo)
    chaves: Mutex<HashMap<String, Option<String>>>,
    listas: Mutex<CacheLista>,
    /// as chamadas gravadas para a depuração (`dados\online\chamadas`)
    pub chamadas: chamadas::Chamadas,
}

fn invalido(m: impl Into<String>) -> String {
    m.into()
}

impl Online {
    /// Lê `online.json` da pasta de dados (arquivo ausente ou inválido = nada aceito, nada configurado).
    pub fn abrir(dados: &Path) -> Self {
        let estado =
            std::fs::read_to_string(dados.join("online.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let estado: ArquivoOnline = estado;
        Self {
            chamadas: chamadas::Chamadas::abrir(&dados.join("online").join("chamadas"), estado.depuracao.clone()),
            pasta: dados.to_path_buf(),
            estado: RwLock::new(estado),
            chaves: Mutex::new(HashMap::new()),
            listas: Mutex::new(HashMap::new()),
        }
    }

    fn gravar(&self, e: &ArquivoOnline) -> Result<(), String> {
        let p = self.pasta.join("online.json");
        let tmp = self.pasta.join("online.json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(e).unwrap_or_default())
            .map_err(|e| format!("não deu para gravar online.json: {e}"))?;
        std::fs::rename(&tmp, &p).map_err(|e| format!("não deu para gravar online.json: {e}"))
    }

    fn mudar(&self, f: impl FnOnce(&mut ArquivoOnline) -> Result<(), String>) -> Result<(), String> {
        let mut g = self.estado.write().unwrap();
        let mut novo = g.clone();
        f(&mut novo)?;
        self.gravar(&novo)?;
        *g = novo;
        Ok(())
    }

    pub fn arquivo(&self) -> ArquivoOnline {
        self.estado.read().unwrap().clone()
    }

    // ─── consentimento ───────────────────────────────────────────────────────────────────────────

    /// O aceite vale: foi dado (em qualquer versão do texto) e não foi revogado.
    pub fn aceito(&self) -> bool {
        self.estado.read().unwrap().consentimento.is_some()
    }

    /// O aceite é de uma versão anterior do texto.
    pub fn texto_mudou(&self) -> bool {
        self.estado.read().unwrap().consentimento.as_ref().is_some_and(|a| a.versao_texto != VERSAO_TEXTO)
    }

    /// Aceita o texto da versão `versao` (a que a pessoa leu). Outra versão = recusa: o texto mudou.
    pub fn aceitar(&self, versao: u32, origem: &str) -> Result<(), String> {
        if versao != VERSAO_TEXTO {
            return Err(invalido(format!(
                "o texto do aceite mudou (versão {VERSAO_TEXTO}, recebida {versao}): mostre o texto atual e peça o aceite de novo"
            )));
        }
        self.mudar(|e| {
            e.consentimento =
                Some(Aceite { aceito_em_ms: agora_ms() as u64, versao_texto: VERSAO_TEXTO, origem: origem.chars().take(80).collect() });
            Ok(())
        })
    }

    pub fn revogar(&self) -> Result<(), String> {
        self.mudar(|e| {
            e.consentimento = None;
            e.revogado_em_ms = agora_ms() as u64;
            Ok(())
        })
    }

    pub fn consentimento_ex(&self) -> ex::Consentimento {
        let e = self.estado.read().unwrap();
        let aceite = e.consentimento.as_ref();
        ex::Consentimento {
            aceito: aceite.is_some(),
            aceito_em_unix_ms: aceite.map(|a| a.aceito_em_ms as i64).unwrap_or(0),
            versao_texto: VERSAO_TEXTO,
            titulo: TITULO.into(),
            texto: TEXTO.into(),
            aceito_por: aceite.map(|a| a.origem.clone()).unwrap_or_default(),
            revogado_em_unix_ms: e.revogado_em_ms as i64,
        }
    }

    /// O estado para o contrato: o consentimento e, de cada provedor, só SE há chave.
    pub fn estado_ex(&self) -> ex::EstadoOnline {
        ex::EstadoOnline {
            consentimento: Some(self.consentimento_ex()),
            provedores: provedores::PROVEDORES
                .iter()
                .map(|p| ex::ProvedorOnline {
                    id: p.id.into(),
                    nome: p.nome.into(),
                    chave_configurada: self.chave(p.id).is_some(),
                    recomendados: p.recomendados.iter().map(|r| format!("{}:{}", p.id, r.modelo)).collect(),
                })
                .collect(),
        }
    }

    // ─── chaves ──────────────────────────────────────────────────────────────────────────────────

    fn caminho_chave(&self, provedor: &str) -> PathBuf {
        self.pasta.join("online").join(format!("{provedor}.chave"))
    }

    pub fn chave(&self, provedor: &str) -> Option<String> {
        let mut c = self.chaves.lock().unwrap();
        c.entry(provedor.to_string())
            .or_insert_with(|| {
                let k = crate::segredo::ler_segredo(&self.caminho_chave(provedor));
                k.iter().for_each(|k| segredos::lembrar(k));
                k
            })
            .clone()
    }

    /// A chave para a tela: só o começo e os 4 últimos (`sk-ant-…a1b2`).
    pub fn mascara(&self, provedor: &str) -> Option<String> {
        self.chave(provedor).map(|k| mascarar(&k))
    }

    pub fn gravar_chave(&self, provedor: &str, chave: &str) -> Result<(), String> {
        let chave = chave.trim();
        let de_voz = crate::voz::provedores::PROVEDORES.iter().any(|p| p.chave == provedor);
        if provedores::provedor(provedor).is_none() && crate::tresd::provedores::provedor(provedor).is_none() && !de_voz {
            return Err(format!("provedor desconhecido: {provedor}"));
        }
        if chave.len() < 8 || chave.len() > 1000 || chave.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err("cole só a chave, sem espaços".into());
        }
        segredos::lembrar(chave);
        crate::segredo::gravar_segredo(&self.caminho_chave(provedor), chave)?;
        self.chaves.lock().unwrap().insert(provedor.to_string(), Some(chave.to_string()));
        self.listas.lock().unwrap().remove(provedor);
        Ok(())
    }

    pub fn apagar_chave(&self, provedor: &str) -> Result<(), String> {
        crate::segredo::apagar(&self.caminho_chave(provedor))?;
        self.chaves.lock().unwrap().insert(provedor.to_string(), None);
        self.listas.lock().unwrap().remove(provedor);
        Ok(())
    }

    // ─── URL base ────────────────────────────────────────────────────────────────────────────────

    pub fn url_base(&self, p: &Provedor) -> String {
        self.url_de(p.id, p.url_padrao)
    }

    /// A URL base de um provedor de conversa, 3D ou voz: a trocada, senão a padrão.
    pub fn url_de(&self, id: &str, padrao: &str) -> String {
        self.estado
            .read()
            .unwrap()
            .urls
            .get(id)
            .filter(|u| !u.trim().is_empty())
            .cloned()
            .unwrap_or_else(|| padrao.to_string())
            .trim_end_matches('/')
            .to_string()
    }

    /// Troca a URL base (vazio = volta à padrão). Só http(s); http só para a própria máquina (um proxy local).
    pub fn gravar_url(&self, provedor: &str, url: &str) -> Result<(), String> {
        let padrao = provedores::provedor(provedor)
            .map(|p| p.url_padrao)
            .or_else(|| crate::tresd::provedores::provedor(provedor).map(|p| p.url_padrao))
            .or_else(|| crate::voz::provedores::provedor(provedor).map(|p| p.url_padrao))
            .ok_or_else(|| format!("provedor desconhecido: {provedor}"))?;
        let url = url.trim().trim_end_matches('/');
        if !url.is_empty() {
            let local = url.starts_with("http://127.0.0.1") || url.starts_with("http://localhost");
            if !(url.starts_with("https://") || local) || url.contains(char::is_whitespace) {
                return Err("a URL base precisa começar com https:// (http:// só para 127.0.0.1/localhost)".into());
            }
        }
        self.mudar(|e| {
            if url.is_empty() || url == padrao {
                e.urls.remove(provedor);
            } else {
                e.urls.insert(provedor.to_string(), url.to_string());
            }
            Ok(())
        })?;
        self.listas.lock().unwrap().remove(provedor);
        Ok(())
    }

    // ─── depuração ───────────────────────────────────────────────────────────────────────────────

    /// Troca o que a depuração guarda. Desligar o conteúdo apaga o que já estava gravado dele.
    pub fn gravar_retencao(&self, r: chamadas::Retencao) -> Result<(), String> {
        r.validar()?;
        self.mudar(|e| {
            e.depuracao = r.clone();
            Ok(())
        })?;
        self.chamadas.mudar_retencao(r);
        Ok(())
    }

    // ─── modelos adicionados ─────────────────────────────────────────────────────────────────────

    pub fn modelos(&self) -> Vec<String> {
        self.estado.read().unwrap().modelos.clone()
    }

    /// Adiciona à lista (só com o consentimento aceito: adicionar é escolher usar).
    pub fn adicionar_modelo(&self, nome: &str) -> Result<String, Falha> {
        self.exigir_consentimento()?;
        let id = separar(nome)?.id();
        self.mudar(|e| {
            if !e.modelos.contains(&id) {
                e.modelos.push(id.clone());
            }
            Ok(())
        })
        .map_err(Falha::interna)?;
        Ok(id)
    }

    pub fn remover_modelo(&self, nome: &str) -> Result<(), String> {
        self.mudar(|e| {
            e.modelos.retain(|m| m != nome);
            Ok(())
        })
    }

    // ─── a regra ─────────────────────────────────────────────────────────────────────────────────

    pub fn exigir_consentimento(&self) -> Result<(), Falha> {
        if self.aceito() {
            Ok(())
        } else {
            Err(Falha::nova(
                ex::CodigoErro::ConsentimentoOnline,
                "os modelos online estão bloqueados: aceite o envio de dados para fora do computador (tela Modelos › Online do motor, ou o diálogo do Studio) antes de usar um deles",
            )
            .com_motivo("consentimento_online"))
        }
    }

    /// Tudo o que um pedido a um modelo online precisa: o consentimento, o provedor e a chave.
    pub fn exigir(&self, nome: &str) -> Result<(Alvo, String), Falha> {
        self.exigir_consentimento()?;
        let alvo = separar(nome)?;
        let chave = self.chave(alvo.provedor.id).ok_or_else(|| {
            Falha::nova(
                ex::CodigoErro::ProvedorOnline,
                format!("{}: sem chave configurada (Modelos › Online › Provedores)", alvo.provedor.nome),
            )
            .com_motivo("sem_chave")
        })?;
        Ok((alvo, chave))
    }

    /// O que o modelo aceita: imagem pela tabela/lista do provedor; ao vivo e Escolher, só nos locais.
    pub fn capacidades(&self, alvo: &Alvo) -> Capacidades {
        let imagem = self.listado(alvo).and_then(|m| m.imagem).unwrap_or_else(|| alvo.provedor.aceita_imagem(&alvo.modelo));
        Capacidades { texto: true, imagem, audio: false, video: false, pensamento: true, ferramentas: true, json: true }
    }

    /// O preço (US$ por milhão, entrada e saída): a tabela dos recomendados, senão a lista do provedor.
    pub fn preco(&self, alvo: &Alvo) -> (f64, f64) {
        match alvo.provedor.recomendado(&alvo.modelo).map(|r| r.preco) {
            Some(p) if p.0 > 0.0 => p,
            _ => self.listado(alvo).map(|m| m.preco).unwrap_or((0.0, 0.0)),
        }
    }

    /// Quantos tokens o modelo aceita: o que o provedor listou, senão a tabela; 0 = ninguém diz.
    pub fn contexto(&self, alvo: &Alvo) -> u32 {
        let listado = self.listado(alvo).map(|m| m.contexto).filter(|c| *c > 0);
        listado
            .map(|c| c.min(u64::from(u32::MAX)) as u32)
            .or_else(|| alvo.provedor.recomendado(&alvo.modelo).map(|r| r.contexto))
            .unwrap_or(0)
    }

    fn listado(&self, alvo: &Alvo) -> Option<ModeloListado> {
        self.listas.lock().unwrap().get(alvo.provedor.id).and_then(|(_, l)| l.iter().find(|m| m.id == alvo.modelo).cloned())
    }

    /// Os cabeçalhos de autenticação de cada família.
    pub fn cabecalhos(p: &Provedor, chave: &str) -> Vec<(String, String)> {
        let mut v = match p.familia {
            Familia::Anthropic => {
                vec![("x-api-key".to_string(), chave.to_string()), ("anthropic-version".to_string(), formato::VERSAO_ANTHROPIC.to_string())]
            }
            Familia::OpenAi => vec![("authorization".to_string(), format!("Bearer {chave}"))],
        };
        if p.id == "openrouter" {
            v.push(("x-title".into(), "EvMach Motor LLM".into()));
        }
        v
    }

    /// Os modelos do provedor (`GET /models`), guardados por 10 min. Sem lista no provedor: os recomendados.
    pub fn listar(&self, p: &'static Provedor, forcar: bool) -> Result<Vec<ModeloListado>, Falha> {
        if !forcar
            && let Some((t, l)) = self.listas.lock().unwrap().get(p.id)
            && t.elapsed() < Duration::from_secs(600)
        {
            return Ok(l.clone());
        }
        let chave = self.chave(p.id);
        let recomendados = || {
            p.recomendados
                .iter()
                .map(|r| ModeloListado {
                    id: r.modelo.into(),
                    nome: r.descricao.into(),
                    imagem: Some(r.imagem),
                    preco: r.preco,
                    contexto: u64::from(r.contexto),
                })
                .collect::<Vec<_>>()
        };
        if !p.lista_modelos {
            return Ok(recomendados());
        }
        // o OpenRouter lista sem chave; os outros pedem
        let Some(chave) = chave.or_else(|| (p.id == "openrouter").then(String::new)) else {
            return Err(Falha::nova(ex::CodigoErro::ProvedorOnline, format!("{}: sem chave configurada", p.nome)).com_motivo("sem_chave"));
        };
        let base = self.url_base(p);
        let url = match p.familia {
            Familia::Anthropic => format!("{base}/models?limit=1000"),
            Familia::OpenAi => format!("{base}/models"),
        };
        let cab = if chave.is_empty() { Vec::new() } else { Self::cabecalhos(p, &chave) };
        let v = http::obter_json(&url, &cab, &chave).map_err(|e| e.falha(p.nome))?;
        let lista = ler_lista(p, &v);
        self.listas.lock().unwrap().insert(p.id.to_string(), (Instant::now(), lista.clone()));
        Ok(lista)
    }

    /// "Carregar" um modelo online: confere consentimento, chave e se o provedor conhece o modelo.
    pub fn validar(&self, nome: &str) -> Result<(), Falha> {
        let (alvo, _) = self.exigir(nome)?;
        if !alvo.provedor.lista_modelos {
            return Ok(()); // o provedor não lista: o 1º pedido confere
        }
        let lista = self.listar(alvo.provedor, true)?;
        // openrouter/auto e afins não aparecem na lista
        if lista.is_empty() || lista.iter().any(|m| m.id == alvo.modelo) || alvo.modelo.starts_with("openrouter/") {
            Ok(())
        } else {
            Err(Falha::nova(
                ex::CodigoErro::ModeloInexistente,
                format!("{}: o provedor não lista o modelo \"{}\" para esta chave", alvo.provedor.nome, alvo.modelo),
            )
            .com_motivo("modelo_inexistente"))
        }
    }

    /// O botão "testar" da chave: lista os modelos (ou, sem lista, um pedido mínimo com uma palavra fixa — nenhum
    /// dado do usuário). Devolve quantos modelos e quanto levou.
    pub fn testar_chave(&self, provedor: &str) -> Result<Value, Falha> {
        let p = provedores::provedor(provedor)
            .ok_or_else(|| Falha::nova(ex::CodigoErro::PedidoInvalido, format!("provedor desconhecido: {provedor}")))?;
        let chave = self.chave(p.id).ok_or_else(|| {
            Falha::nova(ex::CodigoErro::ProvedorOnline, format!("{}: sem chave configurada", p.nome)).com_motivo("sem_chave")
        })?;
        let t = Instant::now();
        if p.lista_modelos {
            let l = self.listar(p, true)?;
            return Ok(json!({ "ok": true, "modelos": l.len(), "ms": t.elapsed().as_secs_f64() * 1000.0, "como": "lista de modelos" }));
        }
        let modelo = p.recomendados.first().map(|r| r.modelo).unwrap_or_default();
        let corpo = json!({ "model": modelo, "messages": [{ "role": "user", "content": "Responda só: ok" }], p.campo_max: 16 + p.reserva.0, "stream": false });
        let req = http::Requisicao {
            url: format!("{}/chat/completions", self.url_base(p)),
            cabecalhos: Self::cabecalhos(p, &chave),
            corpo: corpo.to_string(),
        };
        let mut fluxo = http::abrir(&req, &chave, t, &|| false, &mut |_| {}).map_err(|e| e.falha(p.nome))?;
        while let Ok(http::Proxima::Linha(..)) = fluxo.proxima(&|| false) {}
        Ok(json!({ "ok": true, "modelos": 0, "ms": t.elapsed().as_secs_f64() * 1000.0, "como": format!("pedido mínimo a {modelo}") }))
    }
}

/// `sk-ant-api03-abcdef…wxyz` → `sk-ant…wxyz`.
pub fn mascarar(k: &str) -> String {
    let n = k.chars().count();
    if n <= 10 {
        return "••••".into();
    }
    let ini: String = k.chars().take(6).collect();
    let fim: String = k.chars().skip(n - 4).collect();
    format!("{ini}…{fim}")
}

/// A resposta do `GET /models` de cada provedor → a lista.
fn ler_lista(p: &Provedor, v: &Value) -> Vec<ModeloListado> {
    let itens = v["data"].as_array().or_else(|| v["models"].as_array()).cloned().unwrap_or_default();
    let mut l: Vec<ModeloListado> = itens
        .iter()
        .filter_map(|m| {
            let id = m["id"].as_str().or_else(|| m["name"].as_str())?.trim_start_matches("models/").to_string();
            let nome = m["display_name"].as_str().or_else(|| m["name"].as_str()).unwrap_or(&id).trim_start_matches("models/").to_string();
            let modalidades = m["architecture"]["input_modalities"].as_array();
            let imagem = modalidades.map(|a| a.iter().any(|x| x == "image")).or_else(|| p.recomendado(&id).map(|r| r.imagem));
            let por_token = |c: &Value| c.as_str().and_then(|s| s.parse::<f64>().ok()).or_else(|| c.as_f64()).unwrap_or(0.0) * 1e6;
            let preco = match (por_token(&m["pricing"]["prompt"]), por_token(&m["pricing"]["completion"])) {
                (0.0, 0.0) => p.recomendado(&id).map(|r| r.preco).unwrap_or((0.0, 0.0)),
                x => x,
            };
            let contexto = m["context_length"].as_u64().or_else(|| m["max_input_tokens"].as_u64()).unwrap_or(0);
            Some(ModeloListado { id, nome, imagem, preco, contexto })
        })
        .collect();
    l.sort_by(|a, b| a.id.cmp(&b.id));
    l
}
