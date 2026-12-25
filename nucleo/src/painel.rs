//! API HTTP do painel (a tela do app). Só em 127.0.0.1, conferindo `Host` e `Origin`: uma página aberta no
//! navegador não consegue mandar pedidos para cá.

use crate::config::{Config, Residencia};
use crate::geracao::Depuracao;
use crate::saida::{Falha, Saida};
use crate::{Nucleo, sistema};
use axum::extract::{Path, Query, Request, State};
use axum::http::{StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use base64::Engine;
use futures_util::Stream;
use protocolo::externo as ex;
use serde::Deserialize;
use serde_json::{Value, json};
use std::convert::Infallible;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio_stream::StreamExt;
use tokio_stream::wrappers::BroadcastStream;

#[derive(Clone)]
struct App {
    nucleo: Arc<Nucleo>,
    porta: u16,
}

/// status, mensagem e o motivo legível por programa (`consentimento_online`, `chave_invalida`…; vazio = nenhum)
struct Erro(StatusCode, String, String);

impl IntoResponse for Erro {
    fn into_response(self) -> Response {
        if self.2.is_empty() {
            (self.0, Json(json!({ "erro": self.1 }))).into_response()
        } else {
            (self.0, Json(json!({ "erro": self.1, "motivo": self.2 }))).into_response()
        }
    }
}

impl From<Falha> for Erro {
    fn from(f: Falha) -> Self {
        use ex::CodigoErro as C;
        let s = match f.codigo {
            C::ModeloInexistente | C::SessaoInexistente => StatusCode::NOT_FOUND,
            C::SemMemoria | C::ModeloIndisponivel => StatusCode::SERVICE_UNAVAILABLE,
            C::Interno | C::Desconhecido => StatusCode::INTERNAL_SERVER_ERROR,
            // sem o aceite do envio de dados para fora: a tela abre o diálogo do consentimento
            C::ConsentimentoOnline => StatusCode::PRECONDITION_FAILED,
            C::ProvedorOnline => StatusCode::BAD_GATEWAY,
            _ => StatusCode::BAD_REQUEST,
        };
        Erro(s, f.mensagem, f.motivo)
    }
}

fn ruim(msg: impl Into<String>) -> Erro {
    Erro(StatusCode::BAD_REQUEST, msg.into(), String::new())
}

/// O consentimento online ainda não foi aceito: 412 com o motivo (a tela abre o diálogo).
fn sem_consentimento(app: &App) -> Result<(), Erro> {
    app.nucleo.comp.online.exigir_consentimento().map_err(Erro::from)
}

/// Só aceita `Host` 127.0.0.1/localhost na porta do painel e `Origin` igual (ou ausente).
async fn guarda(State(app): State<App>, req: Request, next: Next) -> Result<Response, StatusCode> {
    let validos = [format!("127.0.0.1:{}", app.porta), format!("localhost:{}", app.porta)];
    let host = req.headers().get(header::HOST).and_then(|h| h.to_str().ok()).unwrap_or_default();
    if !validos.iter().any(|v| v == host) {
        return Err(StatusCode::FORBIDDEN);
    }
    if let Some(o) = req.headers().get(header::ORIGIN).and_then(|h| h.to_str().ok())
        && !validos.iter().any(|v| o == format!("http://{v}"))
    {
        return Err(StatusCode::FORBIDDEN);
    }
    Ok(next.run(req).await)
}

fn situacao_nome(s: i32) -> &'static str {
    match ex::Situacao::try_from(s).unwrap_or(ex::Situacao::Desconhecida) {
        ex::Situacao::Desconhecida => "desconhecida",
        ex::Situacao::Ausente => "ausente",
        ex::Situacao::NoDisco => "no_disco",
        ex::Situacao::Carregando => "carregando",
        ex::Situacao::NaRam => "na_ram",
        ex::Situacao::NaVram => "na_vram",
        ex::Situacao::Erro => "erro",
        ex::Situacao::Online => "online",
    }
}

/// Um modelo em JSON para a tela (a situação por nome, a configuração junto).
pub fn modelo_json(m: &ex::Modelo, cfg: &Config) -> Value {
    let c = cfg.modelo(&m.nome);
    let mut v = serde_json::to_value(m).unwrap_or_default();
    v["situacao"] = json!(situacao_nome(m.situacao));
    v["config"] = serde_json::to_value(&c).unwrap_or_default();
    v
}

/// O modelo para a tela, com o que só o catálogo sabe: a descrição e o teste depois do download.
fn modelo_painel(n: &crate::Nucleo, m: &ex::Modelo, cfg: &Config) -> Value {
    use crate::catalogo as c;
    let mut v = modelo_json(m, cfg);
    let pasta = crate::cadastro::pasta_de_texto(&n.pasta_modelos(), &m.nome);
    let d = c::ler_pasta(&pasta);
    // pasta sem modelo completo, mas com origem: um download que parou no meio (continua de onde parou)
    let interrompido = d.is_none() && c::ler_origem(&pasta).is_some();
    let descricao = match &d {
        Some(d) => d.descricao.clone(),
        None if interrompido => "download interrompido: continue para baixar o que falta".into(),
        None => c::CONHECIDOS.iter().find(|k| c::nome_do_repositorio(k.repositorio) == m.nome).map(|k| k.descricao.to_string()).unwrap_or_default(),
    };
    let d_config: Value = d.as_ref().and_then(|_| std::fs::read(pasta.join("config.json")).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    v["teste"] = d.and_then(|d| d.teste).unwrap_or(Value::Null);
    v["descricao"] = json!(descricao);
    v["interrompido"] = json!(interrompido);
    if d_config.is_object() {
        v["formatos"] = c::formatos(&d_config);
    }
    v["proxima_carga"] = json!(n.formato_na_proxima_carga(&m.nome, &cfg.modelo(&m.nome)));
    v["aviso"] = json!(n.aviso_do_modelo(&m.nome, &m.dispositivo));
    v
}

async fn estado(State(app): State<App>) -> Json<Value> {
    let n = &app.nucleo;
    let cfg = n.config();
    let e = n.estado_motor();
    let modelos: Vec<Value> = e.modelos.iter().map(|m| modelo_painel(n, m, &cfg)).collect();
    Json(json!({
        "versao": crate::VERSAO_MOTOR,
        "versao_protocolo": ex::VERSAO_PROTOCOLO,
        "modelos": modelos,
        "clientes": e.clientes, "sessoes": e.sessoes, "na_fila": e.na_fila,
        "ram_total": e.ram_total, "ram_livre": e.ram_livre,
        "placas": sistema::placas(),
        "nucleos_fisicos": sistema::nucleos_fisicos(),
        "threads": rayon::current_num_threads(),
        "pasta_modelos": n.pasta_modelos(),
        "pasta_dados": n.comp.dados.raiz,
        "acessos": n.acessos.lock().unwrap().clone(),
        "avisos": n.avisos.lock().unwrap().iter().cloned().chain(n.aviso_de_memoria()).collect::<Vec<_>>(),
        "downloads": n.downloads.lista(),
        "testes": n.testes.lock().unwrap().clone(),
        "reservas": crate::nivel::reservas(),
    }))
}

async fn modelos(State(app): State<App>) -> Json<Value> {
    let cfg = app.nucleo.config();
    Json(Value::Array(app.nucleo.listar_modelos().iter().map(|m| modelo_painel(&app.nucleo, m, &cfg)).collect()))
}

#[derive(Deserialize, Default)]
struct PedidoCarregar {
    dispositivo: Option<String>,
    residencia: Option<Residencia>,
}

async fn carregar(State(app): State<App>, Path(nome): Path<String>, corpo: Option<Json<PedidoCarregar>>) -> Result<Json<Value>, Erro> {
    let c = corpo.map(|j| j.0).unwrap_or_default();
    if let Some(d) = &c.dispositivo
        && !sistema::dispositivo_valido(d)
    {
        return Err(ruim(format!("dispositivo \"{d}\" não existe nesta máquina")));
    }
    app.nucleo.carregar(&nome, c.dispositivo.as_deref(), c.residencia)?;
    Ok(Json(json!({ "ok": true })))
}

async fn descarregar(State(app): State<App>, Path(nome): Path<String>) -> Result<Json<Value>, Erro> {
    app.nucleo.descarregar(&nome)?;
    Ok(Json(json!({ "ok": true })))
}

/// Roda uma função que bloqueia (rede, disco) fora das threads do servidor.
async fn bloqueando<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, Erro> {
    tokio::task::spawn_blocking(f).await.map_err(|e| Erro(StatusCode::INTERNAL_SERVER_ERROR, e.to_string(), String::new()))?.map_err(ruim)
}

/// Um conhecido que falta baixar, ou um download interrompido (continua de onde parou).
async fn baixar(State(app): State<App>, Path(nome): Path<String>) -> Result<Json<Value>, Erro> {
    let n = app.nucleo.clone();
    bloqueando_falha(move || n.baixar_modelo_de("texto", &nome, "", "painel")).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn cancelar_download(State(app): State<App>, Path(nome): Path<String>) -> Json<Value> {
    cancelar_sem_reclamar(app, "texto", nome).await
}

async fn esquecer_download(State(app): State<App>, Path(nome): Path<String>) -> Json<Value> {
    app.nucleo.downloads.esquecer(&nome);
    Json(json!({ "ok": true }))
}

async fn testar_modelo(State(app): State<App>, Path(nome): Path<String>) -> Result<Json<Value>, Erro> {
    if !crate::gestao::nome_valido(&nome) || crate::catalogo::ler_pasta(&crate::cadastro::pasta_de_texto(&app.nucleo.pasta_modelos(), &nome)).is_none() {
        return Err(ruim(format!("o modelo {nome} não está no disco")));
    }
    app.nucleo.testar_modelo(&nome);
    Ok(Json(json!({ "ok": true })))
}

async fn remover_modelo(State(app): State<App>, Path(nome): Path<String>) -> Result<Json<Value>, Erro> {
    let n = app.nucleo.clone();
    bloqueando(move || n.remover_de("texto", &nome)).await?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct Exportacao {
    /// json | md
    formato: String,
    /// o conteúdo já montado pela tela (os pedidos e as partes escolhidas)
    conteudo: String,
}

fn pasta_exportacoes(app: &App) -> std::path::PathBuf {
    app.nucleo.comp.dados.raiz.join("exportacoes")
}

/// Grava uma exportação da Depuração em `dados\exportacoes\depuracao-<data>_<hora>.<json|md>`. A tela monta o
/// conteúdo (ela já tem os pedidos organizados); aqui só se grava — o download dentro da janela do app não é
/// confiável, e o arquivo fica ao lado dos outros dados.
async fn exportar_depuracao(State(app): State<App>, Json(e): Json<Exportacao>) -> Result<Json<Value>, Erro> {
    let ext = match e.formato.as_str() {
        "json" => "json",
        "md" => "md",
        _ => return Err(ruim("formato: json ou md")),
    };
    if e.conteudo.trim().is_empty() {
        return Err(ruim("nada para exportar"));
    }
    let pasta = pasta_exportacoes(&app);
    std::fs::create_dir_all(&pasta).map_err(|err| ruim(format!("não deu para criar {}: {err}", pasta.display())))?;
    // a tela monta o arquivo com o que recebeu (já sem chaves); esta é a última porta antes do disco
    let conteudo = crate::online::segredos::mascarar_conhecidas(&e.conteudo);
    let mut caminho = pasta.join(format!("depuracao-{}.{ext}", crate::internas::carimbo_local()));
    let mut n = 2;
    while caminho.exists() {
        caminho = pasta.join(format!("depuracao-{}-{n}.{ext}", crate::internas::carimbo_local()));
        n += 1;
    }
    std::fs::write(&caminho, conteudo.as_bytes()).map_err(|err| ruim(format!("não deu para gravar {}: {err}", caminho.display())))?;
    Ok(Json(json!({ "caminho": caminho, "bytes": conteudo.len() })))
}

/// Abre a pasta das exportações no Explorador do Windows.
async fn abrir_exportacoes(State(app): State<App>) -> Result<Json<Value>, Erro> {
    let pasta = pasta_exportacoes(&app);
    std::fs::create_dir_all(&pasta).map_err(|err| ruim(format!("não deu para criar {}: {err}", pasta.display())))?;
    std::process::Command::new("explorer").arg(&pasta).spawn().map_err(|err| ruim(format!("não deu para abrir o Explorador: {err}")))?;
    Ok(Json(json!({ "pasta": pasta })))
}

#[derive(Deserialize)]
struct OpcaoPainel {
    nome: String,
    #[serde(default)]
    descricao: String,
}

#[derive(Deserialize)]
struct PedidoEscolherPainel {
    #[serde(default)]
    modelo: String,
    #[serde(default)]
    sessao_id: String,
    tarefa: String,
    #[serde(default)]
    papel: String,
    situacao: String,
    opcoes: Vec<OpcaoPainel>,
    /// auto | desligada | treino
    #[serde(default)]
    exploracao: String,
}

/// O Escolher pelo painel (o modo "Escolher" da Conversa): mesma fila urgente e mesma camada do gRPC.
async fn escolher(State(app): State<App>, Json(p): Json<PedidoEscolherPainel>) -> Result<Json<ex::Escolha>, Erro> {
    let exploracao = match p.exploracao.as_str() {
        "" | "auto" => ex::Exploracao::Auto,
        "desligada" => ex::Exploracao::Desligada,
        "treino" => ex::Exploracao::Treino,
        outro => return Err(ruim(format!("exploração desconhecida: {outro:?} (auto, desligada ou treino)"))),
    };
    let req = ex::Escolher {
        pedido_id: app.nucleo.comp.proximo_id("e-"),
        tarefa: p.tarefa,
        sessao_id: p.sessao_id,
        modelo: p.modelo,
        situacao: p.situacao,
        opcoes: p.opcoes.into_iter().map(|o| ex::OpcaoEscolha { nome: o.nome, descricao: o.descricao }).collect(),
        exploracao: exploracao as i32,
        prazo_ms: 0,
        papel: p.papel,
        imagens: Vec::new(),
    };
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.nucleo.escolher(req, crate::escolher::Resposta::Direta(tx)).map_err(|f| ruim(f.mensagem))?;
    let r = rx.await.map_err(|_| Erro(StatusCode::INTERNAL_SERVER_ERROR, "o motor não respondeu ao Escolher".into(), String::new()))?;
    r.map(Json).map_err(|f| ruim(f.mensagem))
}

#[derive(Deserialize)]
struct ParteJson {
    impacto: String,
    #[serde(default)]
    valor: f32,
    #[serde(default)]
    detalhe: String,
}

#[derive(Deserialize)]
struct ResultadoPainel {
    decisao_id: String,
    #[serde(default)]
    recompensa: f32,
    #[serde(default)]
    r#final: bool,
    #[serde(default = "verdadeiro")]
    executada: bool,
    #[serde(default)]
    partes: Vec<ParteJson>,
    #[serde(default)]
    nota: String,
}

fn verdadeiro() -> bool {
    true
}

/// A recompensa de uma Escolha pelo painel (para treinar na mão, no modo Escolher da Conversa).
async fn resultado(State(app): State<App>, Json(r): Json<ResultadoPainel>) -> Result<Json<Value>, Erro> {
    let r = ex::Resultado {
        decisao_id: r.decisao_id,
        recompensa: r.recompensa,
        r#final: r.r#final,
        executada: r.executada,
        partes: r.partes.into_iter().map(|p| ex::ParteRecompensa { impacto: p.impacto, valor: p.valor, detalhe: p.detalhe }).collect(),
        nota: r.nota,
    };
    let n = app.nucleo.clone();
    bloqueando(move || n.resultado(&r)).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn tarefas_aprendizado(State(app): State<App>) -> Result<Json<ex::ListaTarefas>, Erro> {
    let a = app.nucleo.comp.aprendizado.clone();
    bloqueando(move || Ok(a.tarefas())).await.map(Json)
}

#[derive(Deserialize)]
struct QualTarefa {
    #[serde(default)]
    modelo: String,
    tarefa: String,
    /// quantas decisões (0 = 200)
    #[serde(default)]
    max: usize,
}

async fn tarefa_aprendizado(State(app): State<App>, Query(q): Query<QualTarefa>) -> Result<Json<ex::DetalheTarefa>, Erro> {
    let (a, modelo) = (app.nucleo.comp.aprendizado.clone(), app.nucleo.modelo_ou_padrao(&q.modelo));
    bloqueando(move || match a.tarefa_com(&modelo, &q.tarefa, if q.max == 0 { 200 } else { q.max }) {
        Ok(d) => Ok(d),
        // tarefa que não existe (nunca usada, ou recém-zerada): a tela mostra vazia, não um erro
        Err(_) if !a.tarefas().tarefas.iter().any(|t| t.modelo == modelo && t.tarefa == q.tarefa) => Ok(ex::DetalheTarefa::default()),
        Err(e) => Err(e),
    })
    .await
    .map(Json)
}

async fn zerar_tarefa(State(app): State<App>, Json(q): Json<QualTarefa>) -> Result<Json<Value>, Erro> {
    let (a, modelo) = (app.nucleo.comp.aprendizado.clone(), app.nucleo.modelo_ou_padrao(&q.modelo));
    bloqueando(move || a.zerar(&modelo, &q.tarefa)).await?;
    Ok(Json(json!({ "ok": true })))
}

/// Nome de arquivo com o que der da tarefa (o resto vira `_`).
fn nome_arquivo(t: &str) -> String {
    let s: String = t.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '.' { c } else { '_' }).collect();
    s.chars().take(80).collect()
}

/// Exporta a tarefa para `dados\exportacoes\aprendizado-<tarefa>-<data>.mllm` (o mesmo arquivo do ExportarTarefa).
async fn exportar_tarefa(State(app): State<App>, Json(q): Json<QualTarefa>) -> Result<Json<Value>, Erro> {
    let (a, modelo) = (app.nucleo.comp.aprendizado.clone(), app.nucleo.modelo_ou_padrao(&q.modelo));
    let pasta = pasta_exportacoes(&app);
    bloqueando(move || {
        let conteudo = a.exportar(&modelo, &q.tarefa)?;
        std::fs::create_dir_all(&pasta).map_err(|e| format!("não deu para criar {}: {e}", pasta.display()))?;
        let caminho = pasta.join(format!("aprendizado-{}-{}.mllm", nome_arquivo(&q.tarefa), crate::internas::carimbo_local()));
        std::fs::write(&caminho, &conteudo).map_err(|e| format!("não deu para gravar {}: {e}", caminho.display()))?;
        Ok(json!({ "caminho": caminho, "bytes": conteudo.len() }))
    })
    .await
    .map(Json)
}

#[derive(Deserialize)]
struct ImportarTarefa {
    #[serde(default)]
    modelo: String,
    tarefa: String,
    conteudo_base64: String,
}

async fn importar_tarefa(State(app): State<App>, Json(q): Json<ImportarTarefa>) -> Result<Json<Value>, Erro> {
    let (a, modelo) = (app.nucleo.comp.aprendizado.clone(), app.nucleo.modelo_ou_padrao(&q.modelo));
    let conteudo = base64::engine::general_purpose::STANDARD.decode(q.conteudo_base64.trim()).map_err(|e| ruim(format!("arquivo inválido (base64): {e}")))?;
    bloqueando(move || a.importar(&modelo, &q.tarefa, &conteudo)).await?;
    Ok(Json(json!({ "ok": true })))
}

/// Uma operação do aprendizado: resolve o modelo, roda fora das threads do servidor e devolve o JSON.
async fn no_aprendizado<T: serde::Serialize + Send + 'static>(
    app: &App,
    modelo: &str,
    f: impl FnOnce(&crate::aprendizado::Aprendizado, &str) -> Result<T, String> + Send + 'static,
) -> Result<Json<Value>, Erro> {
    let (a, modelo) = (app.nucleo.comp.aprendizado.clone(), app.nucleo.modelo_ou_padrao(modelo));
    bloqueando(move || f(&a, &modelo).map(|v| serde_json::to_value(v).unwrap_or_default())).await.map(Json)
}

/// Situação × opção com o valor aprendido (calculado agora, pela conta da decisão).
async fn matriz_aprendizado(State(app): State<App>, Query(q): Query<QualTarefa>) -> Result<Json<Value>, Erro> {
    no_aprendizado(&app, &q.modelo.clone(), move |a, m| a.matriz(m, &q.tarefa)).await
}

#[derive(Deserialize)]
struct QualCelula {
    #[serde(default)]
    modelo: String,
    tarefa: String,
    linha: String,
    opcao: String,
}

async fn celula_aprendizado(State(app): State<App>, Query(q): Query<QualCelula>) -> Result<Json<Value>, Erro> {
    no_aprendizado(&app, &q.modelo.clone(), move |a, m| a.celula(m, &q.tarefa, &q.linha, &q.opcao)).await
}

async fn ajustes_aprendizado(State(app): State<App>, Query(q): Query<QualTarefa>) -> Result<Json<Value>, Erro> {
    no_aprendizado(&app, &q.modelo.clone(), move |a, m| a.ajustes(m, &q.tarefa)).await
}

#[derive(Deserialize)]
struct CorpoAjuste {
    #[serde(default)]
    modelo: String,
    tarefa: String,
    /// vazio = o limite da exploração
    #[serde(default)]
    opcao: String,
    /// somar | travar | forcar | proibir; ausente = tira o ajuste
    tipo: Option<crate::aprendizado::ajustes::TipoAjuste>,
    valor: Option<f32>,
}

async fn ajustar_aprendizado(State(app): State<App>, Json(c): Json<CorpoAjuste>) -> Result<Json<Value>, Erro> {
    no_aprendizado(&app, &c.modelo.clone(), move |a, m| {
        if c.opcao.is_empty() {
            a.limitar_exploracao(m, &c.tarefa, c.valor)
        } else {
            a.ajustar(m, &c.tarefa, &c.opcao, c.tipo.map(|t| (t, c.valor.unwrap_or(0.0))), "manual")
        }
    })
    .await
}

async fn sugestoes_aprendizado(State(app): State<App>, Query(q): Query<QualTarefa>) -> Result<Json<Value>, Erro> {
    no_aprendizado(&app, &q.modelo.clone(), move |a, m| a.sugestoes(m, &q.tarefa)).await
}

#[derive(Deserialize)]
struct CorpoSugestao {
    #[serde(default)]
    modelo: String,
    tarefa: String,
    id: String,
    aceitar: bool,
}

async fn decidir_sugestao(State(app): State<App>, Json(c): Json<CorpoSugestao>) -> Result<Json<Value>, Erro> {
    no_aprendizado(&app, &c.modelo.clone(), move |a, m| {
        if c.aceitar { a.aceitar_sugestao(m, &c.tarefa, &c.id) } else { a.recusar_sugestao(m, &c.tarefa, &c.id) }
    })
    .await
}

async fn pontos_aprendizado(State(app): State<App>, Query(q): Query<QualTarefa>) -> Result<Json<Value>, Erro> {
    no_aprendizado(&app, &q.modelo.clone(), move |a, m| Ok(a.pontos(m, &q.tarefa))).await
}

#[derive(Deserialize)]
struct CorpoPonto {
    #[serde(default)]
    modelo: String,
    tarefa: String,
    #[serde(default)]
    nome: String,
    #[serde(default)]
    id: String,
}

async fn criar_ponto(State(app): State<App>, Json(c): Json<CorpoPonto>) -> Result<Json<Value>, Erro> {
    no_aprendizado(&app, &c.modelo.clone(), move |a, m| a.criar_ponto(m, &c.tarefa, &c.nome)).await
}

async fn voltar_ponto(State(app): State<App>, Json(c): Json<CorpoPonto>) -> Result<Json<Value>, Erro> {
    no_aprendizado(&app, &c.modelo.clone(), move |a, m| a.voltar_ao_ponto(m, &c.tarefa, &c.id)).await
}

async fn apagar_ponto(State(app): State<App>, Json(c): Json<CorpoPonto>) -> Result<Json<Value>, Erro> {
    no_aprendizado(&app, &c.modelo.clone(), move |a, m| a.apagar_ponto(m, &c.tarefa, &c.id)).await
}

/// Abre a pasta do aprendizado no Explorador do Windows.
async fn abrir_aprendizado(State(app): State<App>) -> Result<Json<Value>, Erro> {
    let pasta = app.nucleo.comp.dados.raiz.join("aprendizado");
    std::fs::create_dir_all(&pasta).map_err(|err| ruim(format!("não deu para criar {}: {err}", pasta.display())))?;
    std::process::Command::new("explorer").arg(&pasta).spawn().map_err(|err| ruim(format!("não deu para abrir o Explorador: {err}")))?;
    Ok(Json(json!({ "pasta": pasta })))
}

// ─── Comparar modelos ────────────────────────────────────────────────────────────────────────────────

async fn comparacao_catalogo(State(app): State<App>) -> Result<Json<Value>, Erro> {
    let c = app.nucleo.comparador.clone();
    bloqueando(move || Ok(c.catalogo())).await.map(Json)
}

async fn comparacao_iniciar(State(app): State<App>, Json(cfg): Json<crate::comparacao::ConfigRodada>) -> Result<Json<Value>, Erro> {
    let id = app.nucleo.comparador.iniciar(app.nucleo.clone(), cfg).map_err(ruim)?;
    Ok(Json(json!({ "id": id })))
}

async fn comparacao_andamento(State(app): State<App>) -> Json<crate::comparacao::Andamento> {
    Json(app.nucleo.comparador.andamento())
}

async fn comparacao_cancelar(State(app): State<App>) -> Json<Value> {
    app.nucleo.comparador.cancelar();
    Json(json!({ "ok": true }))
}

async fn comparacao_historico(State(app): State<App>) -> Result<Json<Value>, Erro> {
    let c = app.nucleo.comparador.clone();
    bloqueando(move || Ok(json!(c.historico()))).await.map(Json)
}

#[derive(Deserialize)]
struct QualRodada {
    id: String,
}

async fn comparacao_resultado(State(app): State<App>, Query(q): Query<QualRodada>) -> Result<Json<Value>, Erro> {
    let c = app.nucleo.comparador.clone();
    bloqueando(move || c.resultado(&q.id)).await.map(Json)
}

async fn comparacao_apagar(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Value>, Erro> {
    let c = app.nucleo.comparador.clone();
    bloqueando(move || c.apagar(&id)).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn comparacao_abrir_pasta(State(app): State<App>) -> Result<Json<Value>, Erro> {
    let pasta = app.nucleo.comparador.pasta_resultados();
    std::fs::create_dir_all(&pasta).map_err(|err| ruim(format!("não deu para criar {}: {err}", pasta.display())))?;
    std::process::Command::new("explorer").arg(&pasta).spawn().map_err(|err| ruim(format!("não deu para abrir o Explorador: {err}")))?;
    Ok(Json(json!({ "pasta": pasta })))
}

/// O PNG de um cenário de imagem (embutido, senão de `dados\comparacao\imagens`).
async fn comparacao_imagem(State(app): State<App>, Path(nome): Path<String>) -> Result<Response, Erro> {
    let b = crate::comparacao::imagem(&app.nucleo.comp.dados.raiz, &nome).ok_or_else(|| Erro(StatusCode::NOT_FOUND, format!("imagem {nome} não encontrada"), String::new()))?;
    Ok(([(header::CONTENT_TYPE, "image/png"), (header::CACHE_CONTROL, "max-age=3600")], b).into_response())
}

/// As ferramentas internas (calculadora, calendário, busca): o modo e cada uma, com se está ligada.
async fn ferramentas_internas(State(app): State<App>) -> Json<Value> {
    Json(serde_json::to_value(crate::internas::lista(&app.nucleo.config().ferramentas_internas)).unwrap_or_default())
}

/// Os recomendados para rodar junto com o jogo, com as medidas e se já estão nesta máquina.
async fn recomendados(State(app): State<App>) -> Json<Value> {
    Json(json!({ "recomendados": crate::recomendados::listar(&app.nucleo.pasta_modelos()) }))
}

#[derive(Deserialize)]
struct Busca {
    #[serde(default)]
    q: String,
    /// só os que rodam neste motor (padrão: sim)
    so: Option<bool>,
    /// vazio = texto
    #[serde(default)]
    funcao: String,
}

async fn buscar_hf(State(app): State<App>, Query(b): Query<Busca>) -> Result<Json<Value>, Erro> {
    let n = app.nucleo.clone();
    if !matches!(b.funcao.as_str(), "" | "texto") {
        let achados = bloqueando(move || crate::huggingface::buscar_de(&b.funcao, &b.q, n.token_hf().as_deref())).await?;
        return Ok(Json(json!({ "resultados": achados })));
    }
    let achados = bloqueando(move || {
        crate::huggingface::buscar(&b.q, b.so.unwrap_or(true), n.token_hf().as_deref(), &crate::huggingface::Maquina::desta(), &n.pasta_modelos())
    })
    .await?;
    Ok(Json(json!({ "resultados": achados })))
}

#[derive(Deserialize)]
struct PedidoBaixarHf {
    repositorio: String,
}

async fn baixar_hf(State(app): State<App>, Json(p): Json<PedidoBaixarHf>) -> Result<Json<Value>, Erro> {
    let n = app.nucleo.clone();
    let novo = crate::cadastro::NovoModelo {
        pedido: crate::cadastro::leitura::Pedido { endereco: p.repositorio, ..Default::default() },
        baixar: true,
        ..Default::default()
    };
    let a = bloqueando(move || {
        // um do catálogo, ou já adicionado: só falta baixar
        let pasta = crate::huggingface::pasta_para(novo.pedido.endereco.trim(), &n.pasta_modelos());
        if n.baixavel("texto", &pasta).is_ok() {
            return n.baixar_modelo_de("texto", &pasta, "", "painel").map(|b| json!(b)).map_err(|f| f.mensagem);
        }
        n.adicionar_modelo(&novo).map(|a| json!(a))
    })
    .await?;
    Ok(Json(json!({ "ok": true, "modelo": a })))
}

// ─── os modelos que a pessoa adiciona ────────────────────────────────────────────────────────────

async fn ler_cadastro(State(app): State<App>) -> Json<Value> {
    Json(json!(app.nucleo.cadastro.lista()))
}

/// O que é o modelo, antes de salvar ou baixar.
async fn ler_para_adicionar(State(app): State<App>, Json(p): Json<crate::cadastro::leitura::Pedido>) -> Result<Json<Value>, Erro> {
    let n = app.nucleo.clone();
    bloqueando(move || n.ler_para_adicionar(&p)).await.map(|l| Json(json!(l)))
}

async fn adicionar_modelo(State(app): State<App>, Json(m): Json<crate::cadastro::NovoModelo>) -> Result<Json<Value>, Erro> {
    let n = app.nucleo.clone();
    bloqueando(move || n.adicionar_modelo(&m)).await.map(|a| Json(json!(a)))
}

async fn editar_adicionado(
    State(app): State<App>,
    Path((funcao, id)): Path<(String, String)>,
    Json(a): Json<crate::cadastro::Ajustes>,
) -> Result<Json<Value>, Erro> {
    let n = app.nucleo.clone();
    bloqueando(move || n.editar_adicionado(&funcao, &id, &a)).await.map(|a| Json(json!(a)))
}

/// Se há token do Hugging Face e de qual conta — o token em si nunca volta para a tela.
async fn ler_token_hf(State(app): State<App>) -> Json<Value> {
    match crate::segredo::ler(&app.nucleo.comp.dados.raiz) {
        Some((conta, _)) => Json(json!({ "configurado": true, "conta": conta })),
        None => Json(json!({ "configurado": false, "conta": "" })),
    }
}

#[derive(Deserialize)]
struct PedidoToken {
    token: String,
}

/// Confere o token no Hugging Face (de quem é) e guarda criptografado.
async fn gravar_token_hf(State(app): State<App>, Json(p): Json<PedidoToken>) -> Result<Json<Value>, Erro> {
    let token = p.token.trim().to_string();
    if token.is_empty() || token.len() > 400 || token.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(ruim("cole só o token (começa com hf_), sem espaços"));
    }
    let dados = app.nucleo.comp.dados.raiz.clone();
    let conta = bloqueando(move || {
        let conta = crate::huggingface::dono_do_token(&token)?;
        crate::segredo::gravar_token(&dados, &conta, &token)?;
        Ok(conta)
    })
    .await?;
    app.nucleo.comp.registro.publicar(json!({ "tipo": "config", "huggingface": "token gravado", "conta": conta }));
    Ok(Json(json!({ "configurado": true, "conta": conta })))
}

async fn apagar_token_hf(State(app): State<App>) -> Result<Json<Value>, Erro> {
    crate::segredo::apagar_token(&app.nucleo.comp.dados.raiz).map_err(ruim)?;
    Ok(Json(json!({ "configurado": false, "conta": "" })))
}

async fn ler_config(State(app): State<App>) -> Json<Config> {
    Json(app.nucleo.config())
}

async fn gravar_config(State(app): State<App>, Json(mut c): Json<Config>) -> Result<Json<Value>, Erro> {
    // os padrões das outras funções têm a sua rota: uma tela aberta há tempo não os desfaz ao salvar o resto
    let atual = app.nucleo.config();
    (c.padroes, c.memoria, c.outros) = (atual.padroes, atual.memoria, atual.outros);
    if crate::online::parece_online(&c.modelo_padrao) && c.modelo_padrao != app.nucleo.config().modelo_padrao {
        sem_consentimento(&app)?;
    }
    app.nucleo.alterar_config(c).map_err(ruim)?;
    Ok(Json(json!({ "ok": true })))
}

/// O padrão de cada função, com o que vale agora.
async fn ler_padroes(State(app): State<App>) -> Result<Json<Value>, Erro> {
    let n = app.nucleo.clone();
    bloqueando(move || Ok(json!(n.padroes()))).await.map(Json)
}

/// Troca o principal e a reserva de uma função, sem tocar nas outras (412 sem o aceite, para um modelo online).
async fn gravar_padrao(State(app): State<App>, Path(funcao): Path<String>, Json(p): Json<crate::config::Padrao>) -> Result<Json<Value>, Erro> {
    let antes = app.nucleo.config().padrao(&funcao).unwrap_or_default();
    let sai_daqui = |m: &str| match funcao.as_str() {
        "3d" => !m.is_empty() && m != crate::tresd::LOCAL,
        _ => crate::online::parece_online(m),
    };
    if (p.modelo != antes.modelo && sai_daqui(&p.modelo)) || (p.reserva != antes.reserva && sai_daqui(&p.reserva)) {
        sem_consentimento(&app)?;
    }
    let n = app.nucleo.clone();
    bloqueando(move || n.trocar_padrao(&funcao, p)).await?;
    ler_padroes(State(app)).await
}

/// Os conjuntos prontos, com a memória somada.
async fn ler_conjuntos(State(app): State<App>, Query(q): Query<crate::conjunto::Escolha>) -> Result<Json<Value>, Erro> {
    let n = app.nucleo.clone();
    bloqueando(move || n.conjuntos(&q).map(|c| json!(c))).await.map(Json)
}

async fn usar_conjunto(State(app): State<App>, Path(id): Path<String>, Query(q): Query<crate::conjunto::Escolha>) -> Result<Json<Value>, Erro> {
    if [&q.texto, &q.voz].into_iter().any(|m| crate::online::parece_online(m)) {
        app.nucleo.comp.online.exigir_consentimento()?;
    }
    let (n, escolha) = (app.nucleo.clone(), q.clone());
    bloqueando(move || n.aplicar_conjunto(&id, &escolha)).await?;
    ler_conjuntos(State(app), Query(q)).await
}

async fn gravar_reserva(State(app): State<App>, Json(r): Json<crate::config::ReservaMemoria>) -> Result<Json<Value>, Erro> {
    let n = app.nucleo.clone();
    bloqueando(move || n.reservar_memoria(r)).await?;
    ler_conjuntos(State(app), Query(crate::conjunto::Escolha::default())).await
}

/// O que a tela lembra entre aberturas (a última aba…).
async fn ler_tela(State(app): State<App>) -> Json<crate::tela::Preferencias> {
    Json(crate::tela::ler(&app.nucleo.comp.dados.raiz))
}

async fn gravar_tela(State(app): State<App>, Json(p): Json<crate::tela::Preferencias>) -> Result<Json<crate::tela::Preferencias>, Erro> {
    crate::tela::gravar(&app.nucleo.comp.dados.raiz, p).map(Json).map_err(ruim)
}

// ─── online ──────────────────────────────────────────────────────────────────────────────────────

/// O estado online para a tela: consentimento (com o texto), provedores (chave só mascarada, URL, recomendados com
/// preço) e os modelos adicionados. A chave em si nunca sai do motor.
async fn online_estado(State(app): State<App>) -> Result<Json<Value>, Erro> {
    let n = app.nucleo.clone();
    let v = bloqueando(move || {
        let o = &n.comp.online;
        let arq = o.arquivo();
        let provedores: Vec<Value> = crate::online::provedores::PROVEDORES
            .iter()
            .map(|p| {
                json!({
                    "id": p.id,
                    "nome": p.nome,
                    "familia": format!("{:?}", p.familia).to_lowercase(),
                    "site_chaves": p.site_chaves,
                    "url_padrao": p.url_padrao,
                    "url_base": arq.urls.get(p.id).cloned().unwrap_or_default(),
                    "chave": o.mascara(p.id),
                    "lista_modelos": p.lista_modelos,
                    "recomendados": p.recomendados.iter().map(|r| json!({
                        "id": format!("{}:{}", p.id, r.modelo), "modelo": r.modelo, "descricao": r.descricao,
                        "imagem": r.imagem, "preco_entrada": r.preco.0, "preco_saida": r.preco.1, "contexto": r.contexto,
                    })).collect::<Vec<_>>(),
                })
            })
            .collect();
        let c = o.consentimento_ex();
        Ok(json!({
            "consentimento": {
                "aceito": c.aceito, "texto_mudou": o.texto_mudou(), "aceito_em_ms": c.aceito_em_unix_ms, "aceito_por": c.aceito_por,
                "revogado_em_ms": c.revogado_em_unix_ms, "versao_texto": c.versao_texto, "titulo": c.titulo, "texto": c.texto,
            },
            "provedores": provedores,
            "modelos": arq.modelos,
            "padrao_efetivo": n.comp.modelo_padrao(),
        }))
    })
    .await?;
    Ok(Json(v))
}

#[derive(Deserialize)]
struct CorpoConsentimento {
    aceitar: bool,
    #[serde(default)]
    versao_texto: u32,
}

async fn online_consentimento(State(app): State<App>, Json(c): Json<CorpoConsentimento>) -> Result<Json<Value>, Erro> {
    let n = app.nucleo.clone();
    bloqueando(move || if c.aceitar { n.aceitar_online(c.versao_texto, "painel") } else { n.revogar_online("painel") }).await?;
    online_estado(State(app)).await
}

#[derive(Deserialize)]
struct CorpoChave {
    chave: String,
}

async fn online_gravar_chave(State(app): State<App>, Path(provedor): Path<String>, Json(c): Json<CorpoChave>) -> Result<Json<Value>, Erro> {
    let n = app.nucleo.clone();
    let p = provedor.clone();
    bloqueando(move || n.comp.online.gravar_chave(&p, &c.chave)).await?;
    // nunca a chave: só que foi gravada, e para qual provedor
    app.nucleo.comp.registro.publicar(json!({ "tipo": "online", "acao": "chave_gravada", "provedor": provedor }));
    app.nucleo.publicar_online();
    Ok(Json(json!({ "ok": true, "chave": app.nucleo.comp.online.mascara(&provedor) })))
}

async fn online_apagar_chave(State(app): State<App>, Path(provedor): Path<String>) -> Result<Json<Value>, Erro> {
    let n = app.nucleo.clone();
    let p = provedor.clone();
    bloqueando(move || n.comp.online.apagar_chave(&p)).await?;
    app.nucleo.comp.registro.publicar(json!({ "tipo": "online", "acao": "chave_apagada", "provedor": provedor }));
    app.nucleo.publicar_online();
    Ok(Json(json!({ "ok": true })))
}

/// Testa a chave: lista os modelos do provedor (ou, sem lista, um pedido mínimo com texto fixo). Só com o
/// consentimento aceito — testar já é falar com o provedor.
async fn online_testar_chave(State(app): State<App>, Path(provedor): Path<String>) -> Result<Json<Value>, Erro> {
    sem_consentimento(&app)?;
    // os de voz: a lista de vozes confere a chave sem gerar nada (nem cobrar)
    if crate::voz::provedores::provedor(&provedor).is_some() {
        let v = app.nucleo.comp.voz.clone();
        let t = std::time::Instant::now();
        let l = bloqueando_falha(move || v.listar_do_provedor(&provedor, "")).await?;
        return Ok(Json(json!({ "ok": true, "modelos": l.len(), "ms": t.elapsed().as_secs_f64() * 1000.0, "como": "lista de vozes" })));
    }
    let o = app.nucleo.comp.online.clone();
    let r = tokio::task::spawn_blocking(move || o.testar_chave(&provedor)).await.map_err(|e| Erro(StatusCode::INTERNAL_SERVER_ERROR, e.to_string(), String::new()))?;
    Ok(Json(r?))
}

#[derive(Deserialize)]
struct CorpoUrl {
    #[serde(default)]
    url: String,
}

async fn online_gravar_url(State(app): State<App>, Path(provedor): Path<String>, Json(c): Json<CorpoUrl>) -> Result<Json<Value>, Erro> {
    app.nucleo.comp.online.gravar_url(&provedor, &c.url).map_err(ruim)?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct ConsultaLista {
    atualizar: bool,
}

/// Os modelos que o provedor oferece para a chave (para escolher qual adicionar).
async fn online_listar_provedor(State(app): State<App>, Path(provedor): Path<String>, Query(q): Query<ConsultaLista>) -> Result<Json<Value>, Erro> {
    sem_consentimento(&app)?;
    let p = crate::online::provedores::provedor(&provedor).ok_or_else(|| ruim(format!("provedor desconhecido: {provedor}")))?;
    let o = app.nucleo.comp.online.clone();
    let r = tokio::task::spawn_blocking(move || o.listar(p, q.atualizar)).await.map_err(|e| Erro(StatusCode::INTERNAL_SERVER_ERROR, e.to_string(), String::new()))?;
    Ok(Json(json!(r?)))
}

#[derive(Deserialize)]
struct CorpoModelo {
    id: String,
}

/// Adiciona um modelo online à lista (412 sem o consentimento: a tela abre o diálogo).
async fn online_adicionar(State(app): State<App>, Json(c): Json<CorpoModelo>) -> Result<Json<Value>, Erro> {
    let id = app.nucleo.comp.online.adicionar_modelo(&c.id)?;
    app.nucleo.comp.registro.publicar(json!({ "tipo": "online", "acao": "modelo_adicionado", "modelo": id }));
    Ok(Json(json!({ "ok": true, "id": id })))
}

async fn online_remover(State(app): State<App>, Path(nome): Path<String>) -> Result<Json<Value>, Erro> {
    app.nucleo.remover_online(&nome).map_err(ruim)?;
    Ok(Json(json!({ "ok": true })))
}

// ─── modelos 3D ──────────────────────────────────────────────────────────────────────────────────

fn tarefa_3d_json(t: &crate::tresd::Tarefa3d) -> Value {
    let mut v = serde_json::to_value(t).unwrap_or_default();
    v["pode_retomar"] = json!(t.pode_retomar());
    v["pode_aperfeicoar"] = json!(t.pode_aperfeicoar());
    v["pode_otimizar"] = json!(t.pode_otimizar());
    v["pode_virar_tiras"] = json!(t.pode_virar_tiras());
    v
}

/// Os provedores 3D (chave só mascarada), o executor local e as tarefas.
async fn estado_3d(State(app): State<App>) -> Result<Json<Value>, Erro> {
    use crate::tresd::provedores::{DATA_DA_TABELA, PROVEDORES};
    let n = app.nucleo.clone();
    bloqueando(move || {
        let (o, t) = (&n.comp.online, &n.comp.tresd);
        let urls = o.arquivo().urls;
        let provedores: Vec<Value> = PROVEDORES
            .iter()
            .map(|p| {
                json!({
                    "id": p.id, "nome": p.nome, "aviso": p.aviso, "site_chaves": p.site_chaves, "url_padrao": p.url_padrao,
                    "url_base": urls.get(p.id).cloned().unwrap_or_default(), "chave": o.mascara(p.id), "prompt_max": p.prompt_max,
                    "modelos": p.modelos.iter().map(|m| json!({ "id": m.id, "descricao": m.descricao, "texto": m.texto, "imagem": m.imagem, "textura": m.textura })).collect::<Vec<_>>(),
                })
            })
            .collect();
        Ok(json!({
            "aceito": o.aceito(),
            "provedores": provedores,
            "tabela_de": DATA_DA_TABELA,
            "local": { "dispositivo": t.config_local().dispositivo, "modelos": com_a_fila(&n, "3d", t.modelos_locais()), "antiga": t.instalacao_antiga() },
            "tarefas": t.tarefas().iter().map(tarefa_3d_json).collect::<Vec<_>>(),
        }))
    })
    .await
    .map(Json)
}

/// Como `bloqueando`, para o que devolve `Falha` (o 412 do aceite precisa chegar à tela).
async fn bloqueando_falha<T: Send + 'static>(f: impl FnOnce() -> Result<T, Falha> + Send + 'static) -> Result<T, Erro> {
    let r = tokio::task::spawn_blocking(f).await.map_err(|e| Erro(StatusCode::INTERNAL_SERVER_ERROR, e.to_string(), String::new()))?;
    Ok(r?)
}

async fn estimar_3d(State(app): State<App>, Json(q): Json<crate::tresd::Pedido3d>) -> Result<Json<Value>, Erro> {
    let t = app.nucleo.comp.tresd.clone();
    bloqueando_falha(move || t.estimar(&q)).await.map(|c| Json(json!({ "custo": c })))
}

#[derive(Deserialize)]
struct Novo3d {
    pedido: crate::tresd::Pedido3d,
    /// base64 (com ou sem `data:…;base64,`)
    #[serde(default)]
    imagem: String,
    #[serde(default)]
    malha: String,
    /// os outros ângulos: direita, costas, esquerda → base64
    #[serde(default)]
    vistas: std::collections::BTreeMap<String, String>,
}

async fn criar_3d(State(app): State<App>, Json(n): Json<Novo3d>) -> Result<Json<Value>, Erro> {
    let abrir = |s: &str, o_que: &str| -> Result<Option<Vec<u8>>, Erro> {
        if s.is_empty() {
            return Ok(None);
        }
        let b = base64::engine::general_purpose::STANDARD.decode(s.split(',').next_back().unwrap_or_default());
        b.map(Some).map_err(|_| ruim(format!("{o_que} não está em base64")))
    };
    let mut a = crate::tresd::Arquivos { imagem: abrir(&n.imagem, "a imagem")?, malha: abrir(&n.malha, "o modelo")?, ..Default::default() };
    for (nome, s) in &n.vistas {
        if let Some(b) = abrir(s, "uma das fotos")? {
            a.vistas.insert(nome.clone(), b);
        }
    }
    let t = app.nucleo.comp.tresd.clone();
    let t = bloqueando_falha(move || t.criar_com(n.pedido, &a, "painel")).await?;
    Ok(Json(tarefa_3d_json(&t)))
}

async fn aperfeicoar_3d(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Value>, Erro> {
    let t = app.nucleo.comp.tresd.clone();
    bloqueando_falha(move || t.aperfeicoar(&id, "painel")).await.map(|t| Json(tarefa_3d_json(&t)))
}

#[derive(Deserialize)]
struct Otimizar3d {
    uso: crate::tresd::Uso,
    #[serde(default)]
    semelhanca: Option<f32>,
}

async fn otimizar_3d(State(app): State<App>, Path(id): Path<String>, Json(o): Json<Otimizar3d>) -> Result<Json<Value>, Erro> {
    let t = app.nucleo.comp.tresd.clone();
    bloqueando_falha(move || t.otimizar(&id, o.uso, o.semelhanca, "painel")).await.map(|t| Json(tarefa_3d_json(&t)))
}

#[derive(Deserialize)]
struct Tiras3d {
    detalhe: crate::tresd::cabelo::Detalhe,
}

async fn tiras_3d(State(app): State<App>, Path(id): Path<String>, Json(o): Json<Tiras3d>) -> Result<Json<Value>, Erro> {
    let t = app.nucleo.comp.tresd.clone();
    bloqueando_falha(move || t.tiras_de_cabelo(&id, o.detalhe, "painel")).await.map(|t| Json(tarefa_3d_json(&t)))
}

async fn abrir_3d_no_blender(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Value>, Erro> {
    let t = app.nucleo.comp.tresd.clone();
    bloqueando_falha(move || t.abrir_no_blender(&id)).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn cancelar_3d(State(app): State<App>, Path(id): Path<String>) -> Json<Value> {
    Json(json!({ "ok": app.nucleo.comp.tresd.cancelar(&id) }))
}

async fn retomar_3d(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Value>, Erro> {
    let t = app.nucleo.comp.tresd.clone();
    bloqueando_falha(move || t.retomar(&id)).await.map(|t| Json(tarefa_3d_json(&t)))
}

async fn apagar_3d(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Value>, Erro> {
    let t = app.nucleo.comp.tresd.clone();
    bloqueando(move || t.apagar(&id)).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn arquivo_3d(State(app): State<App>, Path((id, nome)): Path<(String, String)>) -> Result<Response, Erro> {
    let t = app.nucleo.comp.tresd.clone();
    let tipo = match nome.rsplit('.').next() {
        Some("glb") => "model/gltf-binary",
        Some("png") => "image/png",
        Some("jpg") => "image/jpeg",
        Some("webp") => "image/webp",
        _ => "application/octet-stream",
    };
    let b = bloqueando(move || {
        let p = t.arquivo(&id, &nome).ok_or("este arquivo não existe na tarefa")?;
        std::fs::read(&p).map_err(|e| format!("não deu para ler {}: {e}", p.display()))
    })
    .await?;
    Ok(([(header::CONTENT_TYPE, tipo), (header::CACHE_CONTROL, "no-cache")], b).into_response())
}

/// Abre a pasta da tarefa no Explorador.
async fn abrir_pasta_3d(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Value>, Erro> {
    let t = &app.nucleo.comp.tresd;
    let pasta = t.tarefa(&id).map(|x| t.pasta().join("tarefas").join(x.id)).ok_or_else(|| ruim("esta tarefa 3D não existe"))?;
    std::process::Command::new("explorer").arg(&pasta).spawn().map_err(|e| ruim(format!("não deu para abrir o Explorador: {e}")))?;
    Ok(Json(json!({ "pasta": pasta })))
}

async fn saldo_3d(State(app): State<App>, Path(provedor): Path<String>) -> Result<Json<Value>, Erro> {
    let t = app.nucleo.comp.tresd.clone();
    bloqueando_falha(move || t.saldo(&provedor)).await.map(|c| Json(json!({ "saldo": c })))
}

#[derive(Deserialize)]
struct CorpoLocal3d {
    dispositivo: String,
}

async fn dispositivo_3d(State(app): State<App>, Json(c): Json<CorpoLocal3d>) -> Result<Json<Value>, Erro> {
    let t = app.nucleo.comp.tresd.clone();
    bloqueando(move || t.gravar_dispositivo_local(&c.dispositivo)).await?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct CorpoBaixar3d {
    /// a pessoa viu e aceitou as licenças mostradas na tela
    #[serde(default)]
    aceito: bool,
}

async fn baixar_3d(State(app): State<App>, Path(id): Path<String>, Json(c): Json<CorpoBaixar3d>) -> Result<Json<Value>, Erro> {
    baixar_com_aceite(app, "3d", id, c.aceito).await
}

async fn cancelar_baixar_3d(State(app): State<App>, Path(id): Path<String>) -> Json<Value> {
    cancelar_sem_reclamar(app, "3d", id).await
}

async fn remover_3d(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Value>, Erro> {
    let n = app.nucleo.clone();
    bloqueando(move || n.remover_de("3d", &id)).await?;
    Ok(Json(json!({ "ok": true })))
}

/// A instalação em Python das versões anteriores.
async fn remover_antiga_3d(State(app): State<App>) -> Result<Json<Value>, Erro> {
    let t = app.nucleo.comp.tresd.clone();
    bloqueando(move || t.remover_instalacao_antiga()).await?;
    Ok(Json(json!({ "ok": true })))
}

// ─── imagens ─────────────────────────────────────────────────────────────────────────────────────

/// Os modelos de imagem e as tarefas (a galeria).
async fn estado_imagens(State(app): State<App>) -> Result<Json<Value>, Erro> {
    let n = app.nucleo.clone();
    bloqueando(move || {
        let i = &n.comp.imagens;
        let aceito = |m: &crate::imagens::modelos::ModeloImagem| n.aceites.vale("imagem", m.id, &crate::baixaveis::versao_da_imagem(m));
        Ok(json!({ "modelos": com_a_fila(&n, "imagem", i.modelos(&aceito)), "tarefas": i.tarefas() }))
    })
    .await
    .map(Json)
}

#[derive(Deserialize)]
struct NovaImagem {
    pedido: crate::imagens::PedidoImagem,
    /// base64 (com ou sem `data:…;base64,`)
    #[serde(default)]
    imagens: Vec<String>,
}

async fn criar_imagem(State(app): State<App>, Json(n): Json<NovaImagem>) -> Result<Json<Value>, Erro> {
    let nucleo = app.nucleo.clone();
    let t = bloqueando_falha(move || {
        let abrir = |s: &String| base64::engine::general_purpose::STANDARD.decode(s.split(',').next_back().unwrap_or_default());
        let entradas = n.imagens.iter().map(abrir).collect::<Result<Vec<_>, _>>().map_err(|_| Falha::nova(protocolo::externo::CodigoErro::MidiaInvalida, "a imagem não está em base64"))?;
        nucleo.criar_imagem(n.pedido, &entradas, "painel")
    })
    .await?;
    Ok(Json(json!(t)))
}

async fn cancelar_imagem(State(app): State<App>, Path(id): Path<String>) -> Json<Value> {
    Json(json!({ "ok": app.nucleo.comp.imagens.cancelar(&id) }))
}

async fn apagar_tarefa_imagem(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Value>, Erro> {
    let i = app.nucleo.comp.imagens.clone();
    bloqueando(move || i.apagar(&id)).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn apagar_imagem(State(app): State<App>, Path((id, nome)): Path<(String, String)>) -> Result<Json<Value>, Erro> {
    let i = app.nucleo.comp.imagens.clone();
    bloqueando(move || i.apagar_imagem(&id, &nome)).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn arquivo_imagem(State(app): State<App>, Path((id, nome)): Path<(String, String)>) -> Result<Response, Erro> {
    let i = app.nucleo.comp.imagens.clone();
    let b = bloqueando(move || {
        let p = i.arquivo(&id, &nome).ok_or("esta imagem não existe")?;
        std::fs::read(&p).map_err(|e| format!("não deu para ler {}: {e}", p.display()))
    })
    .await?;
    // uma imagem pronta não muda mais
    Ok(([(header::CONTENT_TYPE, "image/png"), (header::CACHE_CONTROL, "private, max-age=86400")], b).into_response())
}

async fn abrir_pasta_imagem(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Value>, Erro> {
    let i = &app.nucleo.comp.imagens;
    let pasta = i.tarefa(&id).map(|t| i.pasta_da_tarefa(&t.id)).ok_or_else(|| ruim("esta tarefa não existe"))?;
    std::process::Command::new("explorer").arg(&pasta).spawn().map_err(|e| ruim(format!("não deu para abrir o Explorador: {e}")))?;
    Ok(Json(json!({ "pasta": pasta })))
}

async fn baixar_modelo_imagem(State(app): State<App>, Path(id): Path<String>, Json(c): Json<CorpoBaixar3d>) -> Result<Json<Value>, Erro> {
    baixar_com_aceite(app, "imagem", id, c.aceito).await
}

// ─── baixar modelos de qualquer função ───────────────────────────────────────────────────────────

#[derive(Deserialize)]
struct QualFuncao {
    #[serde(default)]
    funcao: String,
}

async fn ler_baixaveis(State(app): State<App>, Query(q): Query<QualFuncao>) -> Result<Json<Value>, Erro> {
    let n = app.nucleo.clone();
    bloqueando_falha(move || {
        let l = n.baixaveis(&q.funcao)?;
        let modelos: Vec<Value> = l
            .modelos
            .iter()
            .map(|b| {
                let mut v = json!(b);
                // só da tela: o contrato conta um pausado como "cancelado"
                v["pausado"] = json!(b.estado != "pronto" && n.fila_downloads.achar(&b.funcao, &b.id).is_some_and(|i| i.pausado));
                v
            })
            .collect();
        Ok(json!({ "modelos": modelos, "disco_livre": l.disco_livre }))
    })
    .await
    .map(Json)
}

async fn pausar_baixavel(State(app): State<App>, Path((funcao, id)): Path<(String, String)>) -> Result<Json<Value>, Erro> {
    let n = app.nucleo.clone();
    bloqueando_falha(move || n.pausar_baixar(&funcao, &id)).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn remover_baixavel(State(app): State<App>, Path((funcao, id)): Path<(String, String)>) -> Result<Json<Value>, Erro> {
    let n = app.nucleo.clone();
    bloqueando(move || n.remover_de(&funcao, &id)).await?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize, Default)]
struct CorpoBaixar {
    /// a `versao_licenca` que a pessoa leu e aceitou
    #[serde(default)]
    licenca_aceita: String,
}

async fn baixar_baixavel(State(app): State<App>, Path((funcao, id)): Path<(String, String)>, Json(c): Json<CorpoBaixar>) -> Result<Json<Value>, Erro> {
    let n = app.nucleo.clone();
    bloqueando_falha(move || n.baixar_modelo_de(&funcao, &id, &c.licenca_aceita, "painel")).await.map(|b| Json(json!(b)))
}

async fn cancelar_baixavel(State(app): State<App>, Path((funcao, id)): Path<(String, String)>) -> Result<Json<Value>, Erro> {
    let n = app.nucleo.clone();
    bloqueando_falha(move || n.cancelar_baixar(&funcao, &id)).await?;
    Ok(Json(json!({ "ok": true })))
}

/// As telas de imagem e 3D dizem só que a pessoa aceitou o texto que acabou de ler: é o de agora.
async fn baixar_com_aceite(app: App, funcao: &'static str, id: String, aceito: bool) -> Result<Json<Value>, Erro> {
    let n = app.nucleo.clone();
    bloqueando_falha(move || {
        let versao = if aceito { n.baixavel(funcao, &id)?.versao_licenca } else { String::new() };
        n.baixar_modelo_de(funcao, &id, &versao, "painel")
    })
    .await?;
    Ok(Json(json!({ "ok": true })))
}

/// Cancela o que estiver baixando ou na fila; se já terminou, não há o que dizer.
async fn cancelar_sem_reclamar(app: App, funcao: &'static str, id: String) -> Json<Value> {
    let n = app.nucleo.clone();
    let r = tokio::task::spawn_blocking(move || n.cancelar_baixar(funcao, &id).is_ok()).await;
    Json(json!({ "ok": r.unwrap_or(false) }))
}

/// Marca os modelos que esperam a vez de baixar.
fn com_a_fila(n: &crate::Nucleo, funcao: &str, mut modelos: Vec<Value>) -> Vec<Value> {
    for m in &mut modelos {
        m["na_fila"] = json!(n.espera_para_baixar(funcao, m["id"].as_str().unwrap_or_default()));
    }
    modelos
}

// ─── música e efeitos ────────────────────────────────────────────────────────────────────────────

async fn estado_som(State(app): State<App>) -> Result<Json<Value>, Erro> {
    let s = app.nucleo.comp.som.clone();
    bloqueando(move || Ok(json!({ "modelos": s.modelos(), "tarefas": s.tarefas() }))).await.map(Json)
}

async fn criar_som(State(app): State<App>, Json(q): Json<crate::som::PedidoSom>) -> Result<Json<Value>, Erro> {
    let n = app.nucleo.clone();
    bloqueando_falha(move || n.criar_som(q, "painel")).await.map(|t| Json(json!(t)))
}

async fn cancelar_som(State(app): State<App>, Path(id): Path<String>) -> Json<Value> {
    Json(json!({ "ok": app.nucleo.comp.som.cancelar(&id) }))
}

async fn apagar_som(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Value>, Erro> {
    let s = app.nucleo.comp.som.clone();
    bloqueando(move || s.apagar(&id)).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn arquivo_som(State(app): State<App>, Path((id, nome)): Path<(String, String)>) -> Result<Response, Erro> {
    let s = app.nucleo.comp.som.clone();
    let b = bloqueando(move || {
        let p = s.arquivo(&id, &nome).ok_or("este som não existe")?;
        std::fs::read(&p).map_err(|e| format!("não deu para ler {}: {e}", p.display()))
    })
    .await?;
    // um som pronto não muda mais
    Ok(([(header::CONTENT_TYPE, "audio/wav"), (header::CACHE_CONTROL, "private, max-age=86400")], b).into_response())
}

async fn abrir_pasta_som(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Value>, Erro> {
    let s = &app.nucleo.comp.som;
    let pasta = s.tarefa(&id).map(|t| s.pasta_da_tarefa(&t.id)).ok_or_else(|| ruim("esta tarefa não existe"))?;
    std::process::Command::new("explorer").arg(&pasta).spawn().map_err(|e| ruim(format!("não deu para abrir o Explorador: {e}")))?;
    Ok(Json(json!({ "pasta": pasta })))
}

async fn remover_modelo_som(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Value>, Erro> {
    let n = app.nucleo.clone();
    bloqueando(move || {
        // o mesmo caminho das outras funções, que também cuida do cadastro e dos padrões
        let funcao = if crate::som::modelos::achar(&id).is_some_and(|m| m.efeito) { "efeito" } else { "musica" };
        n.remover_de(funcao, &id)
    })
    .await?;
    Ok(Json(json!({ "ok": true })))
}

// ─── vídeo para animação ─────────────────────────────────────────────────────────────────────────

async fn estado_movimento(State(app): State<App>) -> Result<Json<Value>, Erro> {
    let m = app.nucleo.comp.movimento.clone();
    bloqueando(move || Ok(json!({ "modelos": m.modelos(), "tarefas": m.tarefas(), "blenders": m.blenders() }))).await.map(Json)
}

async fn criar_movimento(State(app): State<App>, Json(q): Json<crate::movimento::PedidoMovimento>) -> Result<Json<Value>, Erro> {
    let n = app.nucleo.clone();
    bloqueando_falha(move || n.criar_movimento(q, None, "painel")).await.map(|t| Json(json!(t)))
}

async fn cancelar_movimento(State(app): State<App>, Path(id): Path<String>) -> Json<Value> {
    Json(json!({ "ok": app.nucleo.comp.movimento.cancelar(&id) }))
}

async fn apagar_movimento(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Value>, Erro> {
    let m = app.nucleo.comp.movimento.clone();
    bloqueando(move || m.apagar(&id)).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn arquivo_movimento(State(app): State<App>, Path((id, nome)): Path<(String, String)>) -> Result<Response, Erro> {
    let m = app.nucleo.comp.movimento.clone();
    let tipo = match nome.rsplit('.').next() {
        Some("glb") => "model/gltf-binary",
        Some("jpg") => "image/jpeg",
        _ => "application/octet-stream",
    };
    let b = bloqueando(move || {
        let p = m.arquivo(&id, &nome).ok_or("este arquivo não existe")?;
        std::fs::read(&p).map_err(|e| format!("não deu para ler {}: {e}", p.display()))
    })
    .await?;
    Ok(([(header::CONTENT_TYPE, tipo), (header::CACHE_CONTROL, "private, max-age=86400")], b).into_response())
}

async fn abrir_pasta_movimento(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Value>, Erro> {
    let m = &app.nucleo.comp.movimento;
    let pasta = m.tarefa(&id).map(|t| m.pasta_da_tarefa(&t.id)).ok_or_else(|| ruim("esta tarefa não existe"))?;
    std::process::Command::new("explorer").arg(&pasta).spawn().map_err(|e| ruim(format!("não deu para abrir o Explorador: {e}")))?;
    Ok(Json(json!({ "pasta": pasta })))
}

async fn remover_modelo_movimento(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Value>, Erro> {
    let m = app.nucleo.comp.movimento.clone();
    bloqueando(move || m.remover_modelo(&id)).await?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct EscolherArquivo {
    tipo: String,
    #[serde(default)]
    sugestao: String,
}

/// A janela do Windows; `caminho` vazio = a pessoa desistiu.
async fn escolher_do_movimento(Json(e): Json<EscolherArquivo>) -> Result<Json<Value>, Erro> {
    bloqueando(move || crate::movimento::blender::escolher_arquivo(&e.tipo, &e.sugestao))
        .await
        .map(|c| Json(json!({ "caminho": c.map(|c| c.to_string_lossy().into_owned()).unwrap_or_default() })))
}

#[derive(Deserialize)]
struct VideoDoMovimento {
    video: String,
    #[serde(default)]
    t: f64,
}

async fn informacoes_do_video(Query(v): Query<VideoDoMovimento>) -> Result<Json<Value>, Erro> {
    bloqueando(move || crate::midia::informacoes(std::path::Path::new(&v.video))).await.map(|i| Json(json!(i)))
}

async fn quadro_do_video(Query(v): Query<VideoDoMovimento>) -> Result<Response, Erro> {
    let b = bloqueando(move || crate::movimento::Movimento::quadro(&v.video, v.t)).await?;
    Ok(([(header::CONTENT_TYPE, "image/jpeg"), (header::CACHE_CONTROL, "no-store")], b).into_response())
}

async fn levar_ao_blender(State(app): State<App>, Path(id): Path<String>, Json(l): Json<crate::movimento::blender::Levar>) -> Result<Json<Value>, Erro> {
    let m = app.nucleo.comp.movimento.clone();
    bloqueando(move || m.levar_ao_blender(&id, &l)).await.map(Json)
}

#[derive(Deserialize)]
struct EscolherBlender {
    caminho: String,
}

async fn escolher_blender(State(app): State<App>, Json(e): Json<EscolherBlender>) -> Result<Json<Value>, Erro> {
    let m = app.nucleo.comp.movimento.clone();
    bloqueando(move || m.escolher_blender(&e.caminho)).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn addon_do_blender() -> Response {
    ([(header::CONTENT_TYPE, "text/x-python; charset=utf-8")], crate::movimento::blender::SCRIPT).into_response()
}

// ─── vídeo ───────────────────────────────────────────────────────────────────────────────────────

async fn estado_video(State(app): State<App>) -> Result<Json<Value>, Erro> {
    let v = app.nucleo.comp.video.clone();
    bloqueando(move || Ok(json!({ "modelos": v.modelos(), "tarefas": v.tarefas(), "recorte": v.recorte_pronto(), "pasta": v.pasta_da_tarefa("") }))).await.map(Json)
}

#[derive(Deserialize)]
struct NovoVideo {
    pedido: crate::video::PedidoVideo,
    /// base64 (com ou sem `data:…;base64,`); o vídeo de entrada vai pelo caminho, em `pedido.video_caminho`
    #[serde(default)]
    imagens: Vec<String>,
}

async fn criar_video(State(app): State<App>, Json(v): Json<NovoVideo>) -> Result<Json<Value>, Erro> {
    let n = app.nucleo.clone();
    let t = bloqueando_falha(move || {
        let abrir = |s: &String| base64::engine::general_purpose::STANDARD.decode(s.split(',').next_back().unwrap_or_default());
        let imagens = v.imagens.iter().map(abrir).collect::<Result<Vec<_>, _>>().map_err(|_| Falha::nova(protocolo::externo::CodigoErro::MidiaInvalida, "a imagem não está em base64"))?;
        n.criar_video(v.pedido, &imagens, &[], "painel")
    })
    .await?;
    Ok(Json(json!(t)))
}

async fn cancelar_video(State(app): State<App>, Path(id): Path<String>) -> Json<Value> {
    Json(json!({ "ok": app.nucleo.comp.video.cancelar(&id) }))
}

async fn apagar_video(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Value>, Erro> {
    let v = app.nucleo.comp.video.clone();
    bloqueando(move || v.apagar(&id)).await?;
    Ok(Json(json!({ "ok": true })))
}

/// `bytes=a-b`, `bytes=a-` ou `bytes=-n`: o primeiro e o último byte, dentro de `total`.
fn faixa(pedida: &str, total: usize) -> Option<(usize, usize)> {
    let (a, b) = pedida.strip_prefix("bytes=")?.split_once('-')?;
    let (de, ate) = match (a.is_empty(), b.is_empty()) {
        (true, _) => (total.saturating_sub(b.parse().ok()?), total.checked_sub(1)?),
        (false, true) => (a.parse().ok()?, total.checked_sub(1)?),
        (false, false) => (a.parse().ok()?, b.parse::<usize>().ok()?.min(total.checked_sub(1)?)),
    };
    (de <= ate).then_some((de, ate))
}

/// Com `Range`, só o pedaço: sem isso o player da tela não avança nem volta.
async fn arquivo_video(State(app): State<App>, Path((id, nome)): Path<(String, String)>, pedido: axum::http::HeaderMap) -> Result<Response, Erro> {
    let v = app.nucleo.comp.video.clone();
    let tipo = match nome.rsplit('.').next() {
        Some("mp4") => "video/mp4",
        Some("jpg") => "image/jpeg",
        _ => "image/png",
    };
    let b = bloqueando(move || {
        let p = v.arquivo(&id, &nome).ok_or("este arquivo não existe")?;
        std::fs::read(&p).map_err(|e| format!("não deu para ler {}: {e}", p.display()))
    })
    .await?;
    // um vídeo pronto não muda mais
    let comum = [(header::CONTENT_TYPE, tipo), (header::CACHE_CONTROL, "private, max-age=86400"), (header::ACCEPT_RANGES, "bytes")];
    let parte = pedido.get(header::RANGE).and_then(|r| r.to_str().ok()).and_then(|r| faixa(r, b.len()));
    Ok(match parte {
        Some((de, ate)) => {
            let onde = format!("bytes {de}-{ate}/{}", b.len());
            (axum::http::StatusCode::PARTIAL_CONTENT, comum, [(header::CONTENT_RANGE, onde)], b[de..=ate].to_vec()).into_response()
        }
        None => (comum, b).into_response(),
    })
}

async fn abrir_pasta_video(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Value>, Erro> {
    let v = &app.nucleo.comp.video;
    let pasta = v.tarefa(&id).map(|t| v.pasta_da_tarefa(&t.id)).ok_or_else(|| ruim("esta tarefa não existe"))?;
    std::process::Command::new("explorer").arg(&pasta).spawn().map_err(|e| ruim(format!("não deu para abrir o Explorador: {e}")))?;
    Ok(Json(json!({ "pasta": pasta })))
}

async fn cancelar_modelo_imagem(State(app): State<App>, Path(id): Path<String>) -> Json<Value> {
    cancelar_sem_reclamar(app, "imagem", id).await
}

async fn remover_modelo_imagem(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Value>, Erro> {
    let n = app.nucleo.clone();
    bloqueando(move || n.remover_de("imagem", &id)).await?;
    Ok(Json(json!({ "ok": true })))
}

// ─── o modelo de imagem ou vídeo que fica carregado ──────────────────────────────────────────────

async fn ler_carregado(State(app): State<App>) -> Json<Value> {
    use crate::imagens::{Imagens, modelos, residente};
    let c = &app.nucleo.comp;
    let imagem: Vec<_> = modelos::todos().into_iter().filter(|m| Imagens::da_para_carregar(m)).map(|m| m.id).collect();
    let videos = |f: fn(&crate::video::modelos::ModeloVideo) -> bool| -> Vec<_> { crate::video::modelos::MODELOS.iter().filter(|m| f(m)).map(|m| m.id).collect() };
    // "escolhem": os que ficam na placa ou na RAM, como a pessoa quiser
    let escolhem = json!({ "imagem": imagem, "video": videos(crate::video::Video::escolhe_onde_fica) });
    let podem = json!({ "imagem": imagem, "video": videos(crate::video::Video::da_para_carregar) });
    Json(json!({ "atual": c.imagens.residente().visto(), "minutos": residente::PARADO.as_secs() / 60, "podem": podem, "escolhem": escolhem }))
}

/// Volta quando o modelo já está na memória.
async fn carregar_midia(State(app): State<App>, Path((funcao, id)): Path<(String, String)>) -> Result<Json<Value>, Erro> {
    let n = app.nucleo.clone();
    bloqueando_falha(move || n.carregar_modelo(&funcao, &id, &|| false)).await?;
    Ok(Json(json!({ "ok": true })))
}

/// Pré-carregar e onde ficar, dos que não são de texto.
async fn ajustar_modelo(State(app): State<App>, Path((funcao, id)): Path<(String, String)>, Json(a): Json<crate::ajustes::AjusteModelo>) -> Result<Json<Value>, Erro> {
    let n = app.nucleo.clone();
    bloqueando_falha(move || n.ajustar_modelo(&funcao, &id, a)).await?;
    Ok(Json(json!({ "ok": true })))
}

// ─── testar um modelo de qualquer função (testar.rs) ─────────────────────────────────────────────

async fn ler_testes(State(app): State<App>) -> Json<Value> {
    Json(json!({ "andando": app.nucleo.testes.lock().unwrap().clone(), "feitos": app.nucleo.feitos.todos() }))
}

async fn testar_qualquer(State(app): State<App>, Path((funcao, id)): Path<(String, String)>) -> Result<Json<Value>, Erro> {
    let n = app.nucleo.clone();
    bloqueando_falha(move || n.testar_outro(&funcao, &id)).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn parar_teste(State(app): State<App>, Path((funcao, id)): Path<(String, String)>) -> Json<Value> {
    Json(json!({ "ok": app.nucleo.feitos.parar(&funcao, &id) }))
}

async fn amostra_do_teste(State(app): State<App>, Path((funcao, id)): Path<(String, String)>) -> Result<Response, Erro> {
    let j = app.nucleo.feitos.amostra(&funcao, &id).ok_or_else(|| Erro(StatusCode::NOT_FOUND, "este teste não tem amostra".into(), String::new()))?;
    Ok(([(header::CONTENT_TYPE, "image/jpeg"), (header::CACHE_CONTROL, "no-store")], j).into_response())
}

async fn descarregar_midia(State(app): State<App>) -> Result<Json<Value>, Erro> {
    let i = app.nucleo.comp.imagens.clone();
    bloqueando(move || if i.residente().soltar_se_parado() { Ok(()) } else { Err("o modelo está gerando: espere terminar ou cancele a geração".into()) }).await?;
    Ok(Json(json!({ "ok": true })))
}

// ─── fala → texto ────────────────────────────────────────────────────────────────────────────────

async fn estado_fala(State(app): State<App>) -> Json<Value> {
    Json(json!(app.nucleo.comp.fala.estado()))
}

async fn baixar_fala(State(app): State<App>, Path(nome): Path<String>) -> Result<Json<Value>, Erro> {
    let n = app.nucleo.clone();
    bloqueando_falha(move || n.baixar_modelo_de("transcricao", &nome, "", "painel")).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn cancelar_fala(State(app): State<App>, Path(nome): Path<String>) -> Json<Value> {
    let _ = cancelar_sem_reclamar(app, "transcricao", nome).await;
    Json(json!({ "ok": true }))
}

async fn carregar_fala(State(app): State<App>, Path(nome): Path<String>) -> Result<Json<Value>, Erro> {
    let n = app.nucleo.clone();
    bloqueando_falha(move || n.comp.fala.carregar(&nome)).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn descarregar_fala(State(app): State<App>, Path(nome): Path<String>) -> Result<Json<Value>, Erro> {
    let n = app.nucleo.clone();
    // uma transcrição em andamento termina antes
    bloqueando(move || {
        n.comp.fala.descarregar_o(&nome);
        Ok(())
    })
    .await?;
    Ok(Json(json!({ "ok": true })))
}

async fn remover_fala(State(app): State<App>, Path(nome): Path<String>) -> Result<Json<Value>, Erro> {
    let n = app.nucleo.clone();
    bloqueando(move || n.remover_de("transcricao", &nome)).await?;
    Ok(Json(json!({ "ok": true })))
}

// ─── texto → voz ─────────────────────────────────────────────────────────────────────────────────

async fn estado_voz(State(app): State<App>) -> Result<Json<Value>, Erro> {
    use crate::voz::{EMOCOES, Emocao, INTENSIDADE_PADRAO, MAX_CARACTERES, provedores as pv};
    let n = app.nucleo.clone();
    bloqueando(move || {
        let (o, v) = (&n.comp.online, &n.comp.voz);
        let (urls, padrao) = (o.arquivo().urls, n.config().padroes.voz);
        let da_vez = v.vozes.padrao();
        let em_uso = v.em_uso(&padrao);
        let provedores: Vec<Value> = pv::PROVEDORES
            .iter()
            .map(|p| {
                json!({
                    "id": p.id, "nome": p.nome, "chave_de": p.chave, "aviso": p.aviso, "site_chaves": p.site_chaves, "url_padrao": p.url_padrao,
                    "url_base": urls.get(p.id).cloned().unwrap_or_default(), "chave": o.mascara(p.chave),
                    "vozes": p.vozes.iter().map(|x| json!({ "id": x.id, "nome": x.id, "descricao": x.descricao })).collect::<Vec<_>>(),
                })
            })
            .collect();
        let vozes: Vec<Value> = v
            .vozes
            .listar()
            .iter()
            .map(|x| {
                let mut j = json!(x);
                j["padrao"] = json!(x.id == da_vez);
                j
            })
            .collect();
        let modelos: Vec<Value> = v
            .modelos()
            .into_iter()
            .map(|(m, descricao)| {
                let mut j = json!(m);
                j["descricao"] = json!(descricao);
                j
            })
            .collect();
        Ok(json!({
            "aceito": o.aceito(), "modelos": modelos, "provedores": provedores, "vozes": vozes, "padrao": padrao,
            "em_uso": em_uso.as_ref().ok(), "motivo": em_uso.as_ref().err().map(|f| f.mensagem.clone()).unwrap_or_default(),
            "pendentes": v.importador.pendentes(&v.vozes), "transcreve": n.comp.fala.em_uso(&n.config().padroes.transcricao).is_some(),
            "emocoes": EMOCOES.map(Emocao::nome), "intensidade_padrao": INTENSIDADE_PADRAO, "max_caracteres": MAX_CARACTERES, "tabela_de": pv::DATA_DA_TABELA,
            "locais": v.locais().iter().map(|l| l.estado()).collect::<Vec<_>>(),
        }))
    })
    .await
    .map(Json)
}

async fn gravar_voz(State(app): State<App>, Json(r): Json<crate::voz::vozes::Rascunho>) -> Result<Json<Value>, Erro> {
    let v = app.nucleo.comp.voz.clone();
    bloqueando(move || v.vozes.gravar(r)).await.map(|v| Json(json!(v)))
}

async fn apagar_voz(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Value>, Erro> {
    let v = app.nucleo.comp.voz.clone();
    bloqueando(move || v.vozes.apagar(&id)).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn escolher_voz(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Value>, Erro> {
    let v = app.nucleo.comp.voz.clone();
    bloqueando(move || v.vozes.escolher(&id)).await?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct AudioReferencia {
    /// base64 (com ou sem `data:…;base64,`)
    wav: String,
    #[serde(flatten)]
    sobre: crate::voz::vozes::NovaReferencia,
}

async fn gravar_referencia(State(app): State<App>, Path(id): Path<String>, Json(r): Json<AudioReferencia>) -> Result<Json<Value>, Erro> {
    let v = app.nucleo.comp.voz.clone();
    bloqueando(move || {
        let wav = base64::engine::general_purpose::STANDARD.decode(r.wav.split(',').next_back().unwrap_or_default()).map_err(|_| "o áudio não está em base64")?;
        v.vozes.guardar_referencia(&id, &wav, &r.sobre)
    })
    .await
    .map(|v| Json(json!(v)))
}

#[derive(Deserialize)]
struct TextoDaReferencia {
    transcricao: String,
}

async fn corrigir_referencia(State(app): State<App>, Path((id, referencia)): Path<(String, String)>, Json(t): Json<TextoDaReferencia>) -> Result<Json<Value>, Erro> {
    let v = app.nucleo.comp.voz.clone();
    bloqueando(move || {
        let voz = v.vozes.corrigir_transcricao(&id, &referencia, &t.transcricao)?;
        // o programa de voz guarda a gravação preparada com o texto antigo
        v.fechar();
        Ok(voz)
    })
    .await
    .map(|v| Json(json!(v)))
}

/// O que se ouve em cada gravação da voz, para achar um texto que não bate com o áudio.
async fn conferir_referencias(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Value>, Erro> {
    let n = app.nucleo.clone();
    bloqueando(move || {
        let voz = n.comp.voz.vozes.achar(&id).filter(|_| !id.is_empty()).ok_or("esta voz não existe")?;
        let modelo = n.comp.fala.em_uso(&n.config().padroes.transcricao).ok_or("baixe um modelo de fala para texto (tela Modelos) para conferir")?;
        let mut l = Vec::new();
        for (emocao, r) in voz.referencias.iter().flat_map(|(e, l)| l.iter().map(move |r| (*e, r))) {
            let wav = std::fs::read(n.comp.voz.vozes.arquivo(&voz, emocao, r)).map_err(|e| format!("não deu para ler a gravação: {e}"))?;
            let audio = Some(ex::Audio { dados: Some(ex::audio::Dados::Wav(wav)) });
            let p = ex::PedidoTranscrever { modelo: modelo.into(), audio, ..Default::default() };
            let ouvido = n.comp.fala.transcrever(&p, &std::sync::atomic::AtomicBool::new(false)).map_err(|e| e.mensagem)?.texto;
            let ouvido = ouvido.trim();
            l.push(json!({ "id": r.id, "ouvido": ouvido, "difere": crate::voz::importar::texto_difere(&r.transcricao, ouvido), "repete": crate::voz::importar::repete_demais(&r.transcricao) }));
        }
        Ok(json!(l))
    })
    .await
    .map(Json)
}

async fn apagar_referencia(State(app): State<App>, Path((id, referencia)): Path<(String, String)>) -> Result<Json<Value>, Erro> {
    let v = app.nucleo.comp.voz.clone();
    bloqueando(move || v.vozes.apagar_referencia(&id, &referencia)).await.map(|v| Json(json!(v)))
}

fn audio_wav(b: Vec<u8>) -> Response {
    ([(header::CONTENT_TYPE, "audio/wav"), (header::CACHE_CONTROL, "no-store")], b).into_response()
}

// ─── importar gravações (voz/importar.rs) ────────────────────────────────────────────────────────

#[derive(Deserialize)]
struct QualidadeDaVoz {
    qualidade: crate::voz::local::Qualidade,
}

#[derive(Deserialize)]
struct Tomada {
    /// o que gerou a tomada
    modelo: String,
    emocao: String,
    semente: u32,
}

async fn escolher_semente(State(app): State<App>, Path(id): Path<String>, Json(t): Json<Tomada>) -> Result<Json<Value>, Erro> {
    let v = app.nucleo.comp.voz.clone();
    bloqueando(move || v.vozes.escolher_semente(&id, &t.modelo, &t.emocao, t.semente)).await.map(|v| Json(json!(v)))
}

/// Vale na próxima abertura do motor de voz, que é fechado agora.
async fn qualidade_da_voz(State(app): State<App>, Json(q): Json<QualidadeDaVoz>) -> Result<Json<Value>, Erro> {
    let v = app.nucleo.comp.voz.clone();
    bloqueando(move || v.locais().first().map_or(Ok(()), |l| l.gravar_qualidade(q.qualidade)).map(|()| json!({}))).await.map(Json)
}

async fn acao_da_voz_local(State(app): State<App>, Path((nome, acao)): Path<(String, String)>) -> Result<Json<Value>, Erro> {
    let l = app.nucleo.comp.voz.local(&nome).map_err(ruim)?;
    let n = app.nucleo.clone();
    bloqueando(move || {
        match acao.as_str() {
            "baixar" => drop(n.baixar_modelo_de("voz", &nome, "", "painel").map_err(|f| f.mensagem)?),
            // nada baixando: não há o que dizer
            "cancelar" => drop(n.cancelar_baixar("voz", &nome)),
            "carregar" => n.comp.voz.carregar(&nome).map_err(|f| f.mensagem)?,
            "fechar" => l.soltar(),
            "remover" => n.remover_de("voz", &nome)?,
            _ => return Err(format!("ação desconhecida: {acao}")),
        }
        Ok(l.estado())
    })
    .await
    .map(Json)
}

async fn abrir_pasta_das_vozes(State(app): State<App>) -> Result<Json<Value>, Erro> {
    let pasta = app.nucleo.comp.voz.importador.pasta().map_err(ruim)?;
    std::process::Command::new("explorer").arg(&pasta).spawn().map_err(|e| ruim(format!("não deu para abrir o Explorador: {e}")))?;
    Ok(Json(json!({ "pasta": pasta })))
}

async fn ler_importacao(State(app): State<App>) -> Json<Value> {
    Json(json!(app.nucleo.comp.voz.importador.estado()))
}

async fn limpar_importacao(State(app): State<App>) -> StatusCode {
    app.nucleo.comp.voz.importador.limpar();
    StatusCode::NO_CONTENT
}

#[derive(Deserialize)]
struct SobreGravacao {
    nome: String,
    #[serde(default)]
    texto: String,
}

/// O corpo é o arquivo (WAV ou zip), como está.
async fn receber_gravacao(State(app): State<App>, Query(q): Query<SobreGravacao>, corpo: axum::body::Bytes) -> Result<Json<Value>, Erro> {
    let v = app.nucleo.comp.voz.clone();
    bloqueando(move || v.importador.receber(&q.nome, &corpo, &q.texto)).await.map(|i| Json(json!(i)))
}

#[derive(Deserialize)]
struct PastaDaVoz {
    pasta: String,
}

async fn importar_pasta(State(app): State<App>, Json(p): Json<PastaDaVoz>) -> Result<Json<Value>, Erro> {
    let v = app.nucleo.comp.voz.clone();
    bloqueando(move || v.importador.da_pasta(&p.pasta)).await.map(|i| Json(json!(i)))
}

async fn montar_gravacoes(State(app): State<App>, Json(e): Json<crate::voz::importar::Escolha>) -> Result<Json<Value>, Erro> {
    let n = app.nucleo.clone();
    bloqueando(move || {
        let modelo = n.comp.fala.em_uso(&n.config().padroes.transcricao);
        let transcrever = |wav: Vec<u8>| {
            let audio = Some(ex::Audio { dados: Some(ex::audio::Dados::Wav(wav)) });
            let p = ex::PedidoTranscrever { modelo: modelo?.into(), audio, ..Default::default() };
            n.comp.fala.transcrever(&p, &std::sync::atomic::AtomicBool::new(false)).ok().map(|t| t.texto)
        };
        n.comp.voz.importador.montar(&e, &transcrever)
    })
    .await
    .map(|i| Json(json!(i)))
}

async fn salvar_gravacoes(State(app): State<App>, Json(s): Json<crate::voz::importar::Salvar>) -> Result<Json<Value>, Erro> {
    let v = app.nucleo.comp.voz.clone();
    bloqueando(move || v.importador.salvar(&v.vozes, &s)).await.map(|v| Json(json!(v)))
}

async fn ouvir_arquivo(p: Option<std::path::PathBuf>) -> Result<Response, Erro> {
    let p = p.ok_or_else(|| Erro(StatusCode::NOT_FOUND, "este áudio não existe mais".into(), String::new()))?;
    let b = bloqueando(move || std::fs::read(&p).map_err(|e| format!("não deu para ler o áudio: {e}"))).await?;
    Ok(audio_wav(b))
}

async fn ouvir_gravacao(State(app): State<App>, Path(id): Path<usize>) -> Result<Response, Erro> {
    ouvir_arquivo(app.nucleo.comp.voz.importador.audio_da_gravacao(id)).await
}

async fn ouvir_montagem(State(app): State<App>, Path(emocao): Path<String>) -> Result<Response, Erro> {
    ouvir_arquivo(app.nucleo.comp.voz.importador.audio_da_montagem(&emocao)).await
}

async fn ouvir_referencia(State(app): State<App>, Path((id, referencia)): Path<(String, String)>) -> Result<Response, Erro> {
    let v = app.nucleo.comp.voz.clone();
    let b = bloqueando(move || {
        let p = v.vozes.referencia(&id, &referencia).ok_or("a voz não tem esta referência")?;
        std::fs::read(&p).map_err(|e| format!("não deu para ler a referência: {e}"))
    })
    .await?;
    Ok(audio_wav(b))
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct ConsultaVozes {
    idioma: String,
}

async fn vozes_do_provedor(State(app): State<App>, Path(provedor): Path<String>, Query(q): Query<ConsultaVozes>) -> Result<Json<Value>, Erro> {
    let v = app.nucleo.comp.voz.clone();
    bloqueando_falha(move || v.listar_do_provedor(&provedor, &q.idioma)).await.map(|l| Json(json!(l)))
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct TesteVoz {
    texto: String,
    voz: String,
    emocao: String,
    intensidade: f32,
    modelo: String,
    /// experimentar outra tomada, sem guardar
    semente: Option<u32>,
}

/// A tela "Testar": a fala inteira num WAV, com o que falou e em quanto tempo nos cabeçalhos. Fechar a chamada para a
/// geração no meio.
async fn testar_voz(State(app): State<App>, Json(q): Json<TesteVoz>) -> Result<Response, Erro> {
    use std::sync::atomic::{AtomicBool, Ordering};
    struct Desistiu(Arc<AtomicBool>);
    impl Drop for Desistiu {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Relaxed);
        }
    }
    let n = app.nucleo.clone();
    let semente = q.semente;
    let q = ex::PedidoFalar { texto: q.texto, voz: q.voz, emocao: q.emocao, intensidade: q.intensidade, modelo: q.modelo };
    let parar = Arc::new(AtomicBool::new(false));
    let _guarda = Desistiu(parar.clone());
    let (inicio, pcm, primeiro_ms) = bloqueando_falha(move || {
        let (t, mut pcm, mut inicio, mut primeiro_ms) = (std::time::Instant::now(), Vec::new(), None, 0.0);
        n.comp.voz.falar_tomada(&q, semente, &n.config().padroes.voz, "painel", &|| parar.load(Ordering::Relaxed), &mut |p| {
            pcm.extend_from_slice(&p.pcm);
            if inicio.is_none() {
                primeiro_ms = t.elapsed().as_secs_f64() * 1000.0;
                inicio = Some(p);
            }
        })?;
        Ok((inicio.unwrap_or_default(), pcm, primeiro_ms))
    })
    .await?;
    let mut r = audio_wav(crate::voz::wav(inicio.taxa_hz, &pcm));
    for (k, v) in [("x-modelo", inicio.modelo), ("x-do-cache", inicio.do_cache.to_string()), ("x-primeiro-ms", format!("{primeiro_ms:.0}"))] {
        if let Ok(v) = v.parse() {
            r.headers_mut().insert(k, v);
        }
    }
    Ok(r)
}

// ─── desempenho e depuração das chamadas ─────────────────────────────────────────────────────────

#[derive(Deserialize, Default)]
#[serde(default)]
struct ConsultaMedidas {
    desde: u64,
    max: usize,
}

/// O histórico de medidas (locais e online), da mais nova para a mais antiga.
async fn desempenho(State(app): State<App>, Query(q): Query<ConsultaMedidas>) -> Result<Json<Value>, Erro> {
    let n = app.nucleo.clone();
    let max = if q.max == 0 { 1_000 } else { q.max };
    bloqueando(move || Ok(json!({ "medidas": n.comp.desempenho.listar(q.desde, max), "pasta": n.comp.desempenho.pasta() }))).await.map(Json)
}

async fn limpar_desempenho(State(app): State<App>) -> Result<Json<Value>, Erro> {
    let n = app.nucleo.clone();
    bloqueando(move || n.comp.desempenho.limpar()).await?;
    Ok(Json(json!({ "ok": true })))
}

/// A imagem de um pedido recente (JPEG até 1024 px), pelo identificador que o registro traz.
async fn imagem_do_pedido(State(app): State<App>, Path(id): Path<String>) -> Result<Response, Erro> {
    let j = u64::from_str_radix(&id, 16).ok().and_then(|h| app.nucleo.comp.miniaturas.abrir(h));
    let j = j.ok_or_else(|| Erro(StatusCode::NOT_FOUND, "a imagem não está mais na memória".into(), String::new()))?;
    Ok(([(header::CONTENT_TYPE, "image/jpeg"), (header::CACHE_CONTROL, "max-age=3600")], j.as_ref().clone()).into_response())
}

async fn chamadas_online(State(app): State<App>, Query(q): Query<ConsultaMedidas>) -> Json<Value> {
    let c = &app.nucleo.comp.online.chamadas;
    Json(json!({ "chamadas": c.listar(if q.max == 0 { 500 } else { q.max }) }))
}

/// Uma chamada com o conteúdo (se estiver guardado). Já foi gravada sem as chaves.
async fn chamada_online(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Value>, Erro> {
    let n = app.nucleo.clone();
    let r = bloqueando(move || Ok(n.comp.online.chamadas.abrir_uma(&id))).await?;
    let (c, k) = r.ok_or_else(|| Erro(StatusCode::NOT_FOUND, "esta chamada não está mais guardada".into(), String::new()))?;
    Ok(Json(json!({ "chamada": c, "conteudo": k })))
}

/// Grava uma chamada em `dados\exportacoes\chamada-<id>.json`.
async fn exportar_chamada(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Value>, Erro> {
    let (n, pasta) = (app.nucleo.clone(), pasta_exportacoes(&app));
    bloqueando(move || {
        let (c, k) = n.comp.online.chamadas.abrir_uma(&id).ok_or("esta chamada não está mais guardada")?;
        let limpo = crate::online::segredos::mascarar_json(&json!({ "chamada": c, "conteudo": k }));
        let texto = serde_json::to_string_pretty(&limpo).unwrap_or_default();
        std::fs::create_dir_all(&pasta).map_err(|e| format!("não deu para criar {}: {e}", pasta.display()))?;
        let caminho = pasta.join(format!("chamada-{}.json", c.id));
        std::fs::write(&caminho, &texto).map_err(|e| format!("não deu para gravar {}: {e}", caminho.display()))?;
        Ok(json!({ "caminho": caminho, "bytes": texto.len() }))
    })
    .await
    .map(Json)
}

/// Apaga as chamadas guardadas e o conteúdo online que está na memória.
async fn limpar_chamadas(State(app): State<App>) -> Result<Json<Value>, Erro> {
    let n = app.nucleo.clone();
    let apagadas = bloqueando(move || {
        let r = n.comp.online.chamadas.limpar();
        n.comp.registro.esquecer_conteudo_online();
        n.comp.miniaturas.limpar();
        r
    })
    .await?;
    Ok(Json(json!({ "ok": true, "apagadas": apagadas })))
}

fn retencao_json(app: &App) -> Value {
    let c = &app.nucleo.comp.online.chamadas;
    let (quantas, bytes) = c.ocupacao();
    json!({ "retencao": c.retencao(), "chamadas": quantas, "bytes": bytes })
}

async fn ler_retencao(State(app): State<App>) -> Json<Value> {
    Json(retencao_json(&app))
}

async fn gravar_retencao(State(app): State<App>, Json(r): Json<crate::online::chamadas::Retencao>) -> Result<Json<Value>, Erro> {
    let n = app.nucleo.clone();
    bloqueando(move || {
        let desligou = !r.conteudo;
        n.comp.online.gravar_retencao(r)?;
        if desligou {
            n.comp.registro.esquecer_conteudo_online();
        }
        Ok(())
    })
    .await?;
    Ok(Json(retencao_json(&app)))
}

async fn sessoes(State(app): State<App>) -> Json<Value> {
    Json(Value::Array(app.nucleo.listar_sessoes()))
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct ParametrosJson {
    max_tokens: Option<u32>,
    temperatura: Option<f32>,
    top_k: Option<u32>,
    top_p: Option<f32>,
    semente: Option<u64>,
    pensar: Option<bool>,
    candidatos: Option<u32>,
    esquema_json: String,
    parar_em: Vec<String>,
    /// nenhum | basico | depuracao (padrão: depuração)
    detalhe: String,
}

impl ParametrosJson {
    fn ex(&self) -> ex::Parametros {
        ex::Parametros {
            max_tokens: self.max_tokens,
            temperatura: self.temperatura,
            top_k: self.top_k,
            top_p: self.top_p,
            semente: self.semente,
            pensar: self.pensar,
            parar_em: self.parar_em.clone(),
            detalhe: Some(match self.detalhe.as_str() {
                "nenhum" => ex::Detalhe::Nenhum,
                "basico" => ex::Detalhe::Basico,
                _ => ex::Detalhe::Depuracao,
            } as i32),
            esquema_json: self.esquema_json.clone(),
            candidatos: self.candidatos,
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct FerramentaJson {
    nome: String,
    descricao: String,
    /// JSON Schema dos argumentos (objeto ou texto)
    parametros: Value,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct NovaSessao {
    modelo: String,
    system: String,
    parametros: ParametrosJson,
    ferramentas: Vec<FerramentaJson>,
    /// as ferramentas internas padrão da sessão (`None` = o padrão da configuração; `[]` = nenhuma)
    ferramentas_internas: Option<Vec<String>>,
}

fn internas_ex(f: Option<Vec<String>>) -> Option<ex::FerramentasInternas> {
    f.map(|nomes| ex::FerramentasInternas { nomes })
}

async fn abrir_sessao(State(app): State<App>, Json(c): Json<NovaSessao>) -> Result<Json<Value>, Erro> {
    let mut ferramentas = Vec::new();
    for f in c.ferramentas {
        if f.nome.trim().is_empty() {
            return Err(ruim("toda ferramenta precisa de \"nome\""));
        }
        let parametros_json = match f.parametros {
            Value::Null => json!({ "type": "object", "properties": {} }).to_string(),
            Value::String(s) => s,
            v => v.to_string(),
        };
        ferramentas.push(ex::Ferramenta { nome: f.nome.trim().into(), descricao: f.descricao, parametros_json });
    }
    let id = app.nucleo.abrir_sessao(
        ex::AbrirSessao {
            modelo: c.modelo,
            system: c.system,
            parametros: Some(c.parametros.ex()),
            sessao_id: app.nucleo.comp.proximo_id("painel-"),
            ferramentas,
            ferramentas_internas: internas_ex(c.ferramentas_internas),
            ..Default::default()
        },
        "",
        Saida::Painel(app.nucleo.comp.registro.clone()),
    )?;
    Ok(Json(json!({ "sessao_id": id })))
}

async fn fechar_sessao(State(app): State<App>, Path(id): Path<String>) -> Json<Value> {
    Json(json!({ "ok": app.nucleo.fechar_sessao(&id) }))
}

async fn conexoes(State(app): State<App>) -> Json<Value> {
    Json(serde_json::to_value(app.nucleo.comp.conexoes.lock().unwrap().values().cloned().collect::<Vec<_>>()).unwrap_or_default())
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct NovoPedido {
    sessao_id: String,
    texto: String,
    /// imagens em base64 (PNG, JPEG…)
    imagens: Vec<String>,
    /// respostas às chamadas de ferramenta do turno anterior (no lugar do texto)
    resultados: Vec<ResultadoJson>,
    parametros: ParametrosJson,
    comparar_precisao: String,
    camadas_no_decode: bool,
    /// as ferramentas internas deste pedido (`None` = o padrão da sessão/configuração; `[]` = nenhuma)
    ferramentas_internas: Option<Vec<String>>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct ResultadoJson {
    chamada_id: String,
    nome: String,
    conteudo: String,
}

async fn criar_pedido(State(app): State<App>, Json(p): Json<NovoPedido>) -> Result<Json<Value>, Erro> {
    if p.sessao_id.is_empty() {
        return Err(ruim("abra uma conversa antes (sessão)"));
    }
    if p.texto.trim().is_empty() && p.imagens.is_empty() && p.resultados.is_empty() {
        return Err(ruim("escreva uma mensagem"));
    }
    if !matches!(p.comparar_precisao.as_str(), "" | "bf16" | "fp16" | "int8" | "gpu") {
        return Err(ruim("comparar precisão: bf16, fp16, int8 ou gpu"));
    }
    let mut partes = Vec::new();
    for (i, b) in p.imagens.iter().enumerate() {
        let bytes = base64::engine::general_purpose::STANDARD.decode(b.split(',').next_back().unwrap_or_default()).map_err(|_| ruim(format!("a imagem {} não está em base64", i + 1)))?;
        partes.push(ex::Parte { tipo: Some(ex::parte::Tipo::Imagem(ex::Imagem { dados: Some(ex::imagem::Dados::Codificada(bytes)), orcamento_tokens: 0 })) });
    }
    if !p.texto.trim().is_empty() {
        partes.push(ex::Parte { tipo: Some(ex::parte::Tipo::Texto(p.texto.clone())) });
    }
    for r in p.resultados {
        partes.push(ex::Parte { tipo: Some(ex::parte::Tipo::ResultadoFerramenta(ex::ResultadoFerramenta { chamada_id: r.chamada_id, nome: r.nome, conteudo: r.conteudo })) });
    }
    let id = app.nucleo.gerar(
        ex::Gerar {
            sessao_id: p.sessao_id,
            partes,
            parametros: Some(p.parametros.ex()),
            pedido_id: app.nucleo.comp.proximo_id("painel-p"),
            ferramentas_internas: internas_ex(p.ferramentas_internas),
            ..Default::default()
        },
        "painel",
        "",
        Saida::Painel(app.nucleo.comp.registro.clone()),
        Depuracao { comparar_precisao: p.comparar_precisao, camadas_no_decode: p.camadas_no_decode },
    )?;
    Ok(Json(json!({ "pedido_id": id })))
}

async fn cancelar(State(app): State<App>, Path(id): Path<String>) -> Json<Value> {
    Json(json!({ "ok": app.nucleo.cancelar(&id) }))
}

#[derive(Deserialize)]
struct Desde {
    desde: Option<usize>,
}

async fn placa(State(app): State<App>) -> Json<Value> {
    Json(json!({
        "tarefas_instaladas": sistema::tarefas_placa_instaladas(),
        "travado": app.nucleo.clock_travado.load(std::sync::atomic::Ordering::Relaxed),
        "placas": sistema::placas(),
        "memoria_travada": sistema::MEMORIA_TRAVADA.load(std::sync::atomic::Ordering::Relaxed),
    }))
}

async fn instalar_placa() -> Result<Json<Value>, Erro> {
    tokio::task::spawn_blocking(sistema::instalar_tarefas_placa).await.map_err(|e| ruim(e.to_string()))?.map_err(ruim)?;
    Ok(Json(json!({ "ok": true })))
}

/// O próprio motor como cliente do seu gRPC (pipe e TCP): prova que a porta de entrada dos outros programas
/// está funcionando, com a latência de uma chamada.
/// A extensão do VS Code: há VS Code nesta máquina, ela está nele?
async fn vscode_situacao() -> Json<Value> {
    Json(tokio::task::spawn_blocking(crate::vscode::situacao).await.unwrap_or_default())
}

async fn vscode_instalar(State(app): State<App>) -> Result<Json<Value>, Erro> {
    tokio::task::spawn_blocking(move || {
        crate::vscode::instalar(&app.nucleo.comp.dados.raiz)?;
        Ok(crate::vscode::situacao())
    })
    .await
    .unwrap_or_else(|e| Err(e.to_string()))
    .map(Json)
    .map_err(|m| Erro(StatusCode::BAD_REQUEST, m, String::new()))
}

async fn vscode_baixar() -> Result<Response, Erro> {
    let v = crate::vscode::vsix().map_err(|m| Erro(StatusCode::INTERNAL_SERVER_ERROR, m, String::new()))?;
    let nome = format!("attachment; filename=\"motor-llm-{}.vsix\"", crate::vscode::versao());
    Ok(([(header::CONTENT_TYPE, "application/octet-stream".to_string()), (header::CONTENT_DISPOSITION, nome)], v).into_response())
}

async fn testar_grpc(State(app): State<App>) -> Json<Value> {
    let acessos = app.nucleo.acessos.lock().unwrap().clone();
    let mut r = json!({});
    if let Some(tcp) = acessos["tcp"].as_str() {
        r["tcp"] = crate::autoteste::tcp(tcp).await;
    }
    if let Some(pipe) = acessos["pipe"].as_str() {
        r["pipe"] = crate::autoteste::pipe(pipe).await;
    }
    Json(r)
}

async fn historico(State(app): State<App>, Query(q): Query<Desde>) -> Json<Value> {
    let (itens, total) = app.nucleo.comp.registro.historico(q.desde.unwrap_or(0));
    Json(json!({ "itens": itens, "total": total }))
}

async fn eventos(State(app): State<App>) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let rx = app.nucleo.comp.registro.assinar();
    let fluxo = BroadcastStream::new(rx).filter_map(|r| r.ok()).map(|s| Ok(Event::default().data(s)));
    Sse::new(fluxo).keep_alive(KeepAlive::default())
}

/// As rotas `/api/*` (o app acrescenta as telas estáticas como `fallback`).
pub fn rotas(nucleo: Arc<Nucleo>, porta: u16) -> Router {
    let app = App { nucleo, porta };
    Router::new()
        .route("/api/estado", get(estado))
        .route("/api/modelos", get(modelos))
        .route("/api/modelos/{nome}/carregar", post(carregar))
        .route("/api/modelos/{nome}/descarregar", post(descarregar))
        .route("/api/modelos/{nome}", delete(remover_modelo))
        .route("/api/modelos/{nome}/baixar", post(baixar))
        .route("/api/modelos/{nome}/cancelar-download", post(cancelar_download))
        .route("/api/modelos/{nome}/esquecer-download", post(esquecer_download))
        .route("/api/modelos/{nome}/testar", post(testar_modelo))
        .route("/api/recomendados", get(recomendados))
        .route("/api/fala", get(estado_fala))
        .route("/api/fala/{nome}", delete(remover_fala))
        .route("/api/fala/{nome}/baixar", post(baixar_fala))
        .route("/api/fala/{nome}/carregar", post(carregar_fala))
        .route("/api/fala/{nome}/descarregar", post(descarregar_fala))
        .route("/api/fala/{nome}/cancelar", post(cancelar_fala))
        .route("/api/ferramentas", get(ferramentas_internas))
        // uma exportação com camadas e tokens de vários pedidos passa fácil dos 2 MB padrão do axum
        .route("/api/depuracao/exportar", post(exportar_depuracao).layer(axum::extract::DefaultBodyLimit::max(256 << 20)))
        .route("/api/depuracao/abrir-pasta", post(abrir_exportacoes))
        .route("/api/escolher", post(escolher))
        .route("/api/aprendizado/resultado", post(resultado))
        .route("/api/aprendizado/tarefas", get(tarefas_aprendizado))
        .route("/api/aprendizado/tarefa", get(tarefa_aprendizado))
        .route("/api/aprendizado/zerar", post(zerar_tarefa))
        .route("/api/aprendizado/exportar", post(exportar_tarefa))
        // um arquivo exportado (até 20 mil experiências) em base64 passa dos 2 MB padrão do axum
        .route("/api/aprendizado/importar", post(importar_tarefa).layer(axum::extract::DefaultBodyLimit::max(256 << 20)))
        .route("/api/aprendizado/abrir-pasta", post(abrir_aprendizado))
        .route("/api/aprendizado/matriz", get(matriz_aprendizado))
        .route("/api/aprendizado/celula", get(celula_aprendizado))
        .route("/api/aprendizado/ajustes", get(ajustes_aprendizado).put(ajustar_aprendizado))
        .route("/api/aprendizado/sugestoes", get(sugestoes_aprendizado).post(decidir_sugestao))
        .route("/api/aprendizado/pontos", get(pontos_aprendizado).post(criar_ponto).delete(apagar_ponto))
        .route("/api/aprendizado/pontos/voltar", post(voltar_ponto))
        .route("/api/comparacao/catalogo", get(comparacao_catalogo))
        .route("/api/comparacao/iniciar", post(comparacao_iniciar))
        .route("/api/comparacao/andamento", get(comparacao_andamento))
        .route("/api/comparacao/cancelar", post(comparacao_cancelar))
        .route("/api/comparacao/historico", get(comparacao_historico))
        .route("/api/comparacao/resultado", get(comparacao_resultado))
        .route("/api/comparacao/abrir-pasta", post(comparacao_abrir_pasta))
        .route("/api/comparacao/imagem/{nome}", get(comparacao_imagem))
        .route("/api/comparacao/{id}", delete(comparacao_apagar))
        .route("/api/huggingface/buscar", get(buscar_hf))
        .route("/api/huggingface/baixar", post(baixar_hf))
        .route("/api/huggingface/token", get(ler_token_hf).put(gravar_token_hf).delete(apagar_token_hf))
        .route("/api/config", get(ler_config).put(gravar_config))
        .route("/api/padroes", get(ler_padroes))
        .route("/api/padroes/{funcao}", put(gravar_padrao))
        .route("/api/conjuntos", get(ler_conjuntos))
        .route("/api/conjuntos/{id}", put(usar_conjunto))
        .route("/api/reserva-de-memoria", put(gravar_reserva))
        .route("/api/voz", get(estado_voz))
        .route("/api/voz/falar", post(testar_voz))
        .route("/api/voz/provedores/{provedor}/vozes", get(vozes_do_provedor))
        .route("/api/voz/vozes", post(gravar_voz))
        .route("/api/voz/vozes/{id}", delete(apagar_voz))
        .route("/api/voz/vozes/{id}/semente", put(escolher_semente))
        .route("/api/voz/vozes/{id}/padrao", put(escolher_voz))
        // um WAV de até 20 MB, em base64
        .route("/api/voz/vozes/{id}/referencias", post(gravar_referencia).layer(axum::extract::DefaultBodyLimit::max(32 << 20)))
        .route("/api/voz/local", put(qualidade_da_voz))
        .route("/api/voz/local/{nome}/{acao}", post(acao_da_voz_local))
        .route("/api/voz/abrir-pasta", post(abrir_pasta_das_vozes))
        .route("/api/voz/importacao", get(ler_importacao).delete(limpar_importacao))
        .route("/api/voz/importacao/arquivos", post(receber_gravacao).layer(axum::extract::DefaultBodyLimit::max(crate::voz::importar::MAX_ENVIO)))
        .route("/api/voz/importacao/pasta", post(importar_pasta))
        .route("/api/voz/importacao/montar", post(montar_gravacoes))
        .route("/api/voz/importacao/salvar", post(salvar_gravacoes))
        .route("/api/voz/importacao/gravacoes/{id}", get(ouvir_gravacao))
        .route("/api/voz/importacao/montagens/{emocao}", get(ouvir_montagem))
        .route("/api/voz/vozes/{id}/referencias/{referencia}", get(ouvir_referencia).put(corrigir_referencia).delete(apagar_referencia))
        .route("/api/voz/vozes/{id}/conferir", post(conferir_referencias))
        .route("/api/tela", get(ler_tela).put(gravar_tela))
        .route("/api/3d", get(estado_3d))
        .route("/api/3d/estimar", post(estimar_3d))
        // uma imagem e um modelo de até 100 MB cada, em base64
        .route("/api/3d/tarefas", post(criar_3d).layer(axum::extract::DefaultBodyLimit::max(300 << 20)))
        .route("/api/3d/tarefas/{id}", delete(apagar_3d))
        .route("/api/3d/tarefas/{id}/cancelar", post(cancelar_3d))
        .route("/api/3d/tarefas/{id}/retomar", post(retomar_3d))
        .route("/api/3d/tarefas/{id}/aperfeicoar", post(aperfeicoar_3d))
        .route("/api/3d/tarefas/{id}/otimizar", post(otimizar_3d))
        .route("/api/3d/tarefas/{id}/tiras", post(tiras_3d))
        .route("/api/3d/tarefas/{id}/blender", post(abrir_3d_no_blender))
        .route("/api/3d/tarefas/{id}/abrir-pasta", post(abrir_pasta_3d))
        .route("/api/3d/tarefas/{id}/arquivo/{nome}", get(arquivo_3d))
        .route("/api/3d/saldo/{provedor}", get(saldo_3d))
        .route("/api/3d/local", put(dispositivo_3d))
        .route("/api/3d/local/antiga", delete(remover_antiga_3d))
        .route("/api/3d/local/{id}/baixar", post(baixar_3d))
        .route("/api/3d/local/{id}/cancelar", post(cancelar_baixar_3d))
        .route("/api/3d/local/{id}", delete(remover_3d))
        .route("/api/imagens", get(estado_imagens))
        // até três imagens de entrada, em base64
        .route("/api/imagens/tarefas", post(criar_imagem).layer(axum::extract::DefaultBodyLimit::max(300 << 20)))
        .route("/api/imagens/tarefas/{id}", delete(apagar_tarefa_imagem))
        .route("/api/imagens/tarefas/{id}/cancelar", post(cancelar_imagem))
        .route("/api/imagens/tarefas/{id}/abrir-pasta", post(abrir_pasta_imagem))
        .route("/api/imagens/tarefas/{id}/arquivo/{nome}", get(arquivo_imagem).delete(apagar_imagem))
        .route("/api/imagens/modelos/{id}/baixar", post(baixar_modelo_imagem))
        .route("/api/imagens/modelos/{id}/cancelar", post(cancelar_modelo_imagem))
        .route("/api/imagens/modelos/{id}", delete(remover_modelo_imagem))
        .route("/api/baixaveis", get(ler_baixaveis))
        .route("/api/cadastro", get(ler_cadastro).post(adicionar_modelo))
        .route("/api/cadastro/ler", post(ler_para_adicionar))
        .route("/api/cadastro/{funcao}/{id}", put(editar_adicionado))
        .route("/api/baixaveis/{funcao}/{id}", delete(remover_baixavel))
        .route("/api/baixaveis/{funcao}/{id}/pausar", post(pausar_baixavel))
        .route("/api/baixaveis/{funcao}/{id}/baixar", post(baixar_baixavel))
        .route("/api/baixaveis/{funcao}/{id}/cancelar", post(cancelar_baixavel))
        .route("/api/som", get(estado_som))
        .route("/api/som/tarefas", post(criar_som))
        .route("/api/som/tarefas/{id}", delete(apagar_som))
        .route("/api/som/tarefas/{id}/cancelar", post(cancelar_som))
        .route("/api/som/tarefas/{id}/abrir-pasta", post(abrir_pasta_som))
        .route("/api/som/tarefas/{id}/arquivo/{nome}", get(arquivo_som))
        .route("/api/som/modelos/{id}", delete(remover_modelo_som))
        .route("/api/carregado", get(ler_carregado).delete(descarregar_midia))
        .route("/api/carregado/{funcao}/{id}", post(carregar_midia))
        .route("/api/ajustes/{funcao}/{id}", put(ajustar_modelo))
        .route("/api/testes", get(ler_testes))
        .route("/api/testes/{funcao}/{id}", post(testar_qualquer).delete(parar_teste))
        .route("/api/testes/{funcao}/{id}/amostra", get(amostra_do_teste))
        .route("/api/video", get(estado_video))
        .route("/api/video/tarefas", post(criar_video).layer(axum::extract::DefaultBodyLimit::max(300 << 20)))
        .route("/api/video/tarefas/{id}", delete(apagar_video))
        .route("/api/video/tarefas/{id}/cancelar", post(cancelar_video))
        .route("/api/video/tarefas/{id}/abrir-pasta", post(abrir_pasta_video))
        .route("/api/video/tarefas/{id}/arquivo/{nome}", get(arquivo_video))
        .route("/api/movimento", get(estado_movimento))
        .route("/api/movimento/tarefas", post(criar_movimento))
        .route("/api/movimento/tarefas/{id}", delete(apagar_movimento))
        .route("/api/movimento/tarefas/{id}/cancelar", post(cancelar_movimento))
        .route("/api/movimento/tarefas/{id}/abrir-pasta", post(abrir_pasta_movimento))
        .route("/api/movimento/tarefas/{id}/arquivo/{nome}", get(arquivo_movimento))
        .route("/api/movimento/tarefas/{id}/blender", post(levar_ao_blender))
        .route("/api/movimento/modelos/{id}", delete(remover_modelo_movimento))
        .route("/api/movimento/escolher", post(escolher_do_movimento))
        .route("/api/movimento/video", get(informacoes_do_video))
        .route("/api/movimento/quadro", get(quadro_do_video))
        .route("/api/movimento/blender", post(escolher_blender))
        .route("/api/movimento/addon.py", get(addon_do_blender))
        .route("/api/desempenho", get(desempenho).delete(limpar_desempenho))
        .route("/api/depuracao/imagem/{id}", get(imagem_do_pedido))
        .route("/api/online", get(online_estado))
        .route("/api/online/chamadas", get(chamadas_online).delete(limpar_chamadas))
        .route("/api/online/chamadas/{id}", get(chamada_online))
        .route("/api/online/chamadas/{id}/exportar", post(exportar_chamada))
        .route("/api/online/depuracao", get(ler_retencao).put(gravar_retencao))
        .route("/api/online/consentimento", post(online_consentimento))
        .route("/api/online/chaves/{provedor}", put(online_gravar_chave).delete(online_apagar_chave))
        .route("/api/online/chaves/{provedor}/testar", post(online_testar_chave))
        .route("/api/online/provedores/{provedor}/url", put(online_gravar_url))
        .route("/api/online/provedores/{provedor}/modelos", get(online_listar_provedor))
        .route("/api/online/modelos", post(online_adicionar))
        .route("/api/online/modelos/{nome}", delete(online_remover))
        .route("/api/sessoes", get(sessoes).post(abrir_sessao))
        .route("/api/sessoes/{id}", delete(fechar_sessao))
        .route("/api/conexoes", get(conexoes))
        .route("/api/pedidos", post(criar_pedido))
        .route("/api/pedidos/{id}/cancelar", post(cancelar))
        .route("/api/historico", get(historico))
        .route("/api/placa", get(placa))
        .route("/api/placa/instalar", post(instalar_placa))
        .route("/api/testar-grpc", post(testar_grpc))
        .route("/api/vscode", get(vscode_situacao).post(vscode_instalar))
        .route("/api/vscode/extensao", get(vscode_baixar))
        .route("/api/eventos", get(eventos))
        .layer(middleware::from_fn_with_state(app.clone(), guarda))
        .with_state(app)
}

/// Sobe o painel em 127.0.0.1 (porta 0 = uma livre) com as telas em `telas`. Devolve o endereço.
pub async fn servir(nucleo: Arc<Nucleo>, porta: u16, telas: Router) -> std::io::Result<SocketAddr> {
    let ouvinte = tokio::net::TcpListener::bind(("127.0.0.1", porta)).await?;
    let addr = ouvinte.local_addr()?;
    let r = rotas(nucleo.clone(), addr.port()).merge(telas.layer(middleware::from_fn_with_state(App { nucleo, porta: addr.port() }, guarda)));
    tokio::spawn(async move {
        let _ = axum::serve(ouvinte, r).await;
    });
    Ok(addr)
}
