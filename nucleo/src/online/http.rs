//! HTTP dos provedores online (ureq com rustls, o mesmo cliente do resto do motor).
//!
//! - O pedido em fluxo (SSE) roda numa thread própria que entrega as linhas por um canal: quem espera confere o
//!   cancelamento a cada 100 ms e não fica preso numa leitura de rede.
//! - Falha antes do fluxo começar (limite de taxa, provedor sobrecarregado, rede) tenta de novo com espera
//!   crescente, respeitando o `retry-after`; depois que o primeiro token saiu, não repete (o texto já foi entregue).
//! - Toda mensagem de erro passa por `limpar`: a chave nunca vai para o registro, a tela ou o cliente.

use super::segredos;
use super::tempos::{self, TemposRede};
use protocolo::externo as ex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::BufRead;
use std::sync::OnceLock;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

/// Quantas vezes um pedido que falhou antes de começar é repetido (além da primeira).
pub const TENTATIVAS: u32 = 3;
/// Sem nenhuma linha nova por este tempo, o fluxo é dado como morto.
pub const OCIOSO: Duration = Duration::from_secs(180);

/// Um pedido HTTP pronto (cabeçalhos com a chave já postos).
#[derive(Clone)]
pub struct Requisicao {
    pub url: String,
    pub cabecalhos: Vec<(String, String)>,
    pub corpo: String,
}

/// O começo da resposta, com o que se mediu até ali.
struct Chegada {
    status: u16,
    /// `retry-after` (s)
    espera: Option<f64>,
    /// o corpo inteiro, só quando não é 2xx
    corpo: String,
    cabecalhos: Vec<(String, String)>,
    rede: TemposRede,
    /// quando o corpo do pedido terminou de ser entregue ao sistema
    enviado: Option<Instant>,
    /// quando os cabeçalhos da resposta chegaram
    chegou: Instant,
}

/// O que a thread do pedido entrega.
enum Linha {
    Status(Box<Chegada>),
    /// uma linha do corpo e quando ela chegou
    Dado(String, Instant),
    /// um pedaço do corpo binário e quando ele chegou
    Bytes(Vec<u8>, Instant),
    Fim,
    Rede(String, TemposRede),
}

/// Uma tentativa de um pedido, para a depuração. Os cabeçalhos já vêm mascarados e os textos, limpos. `None` = não
/// medido ou não informado.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Tentativa {
    /// 1 = a primeira
    pub numero: u32,
    /// ms desde o começo da chamada
    pub inicio_ms: f64,
    pub dns_ms: Option<f64>,
    pub tcp_ms: Option<f64>,
    pub tls_ms: Option<f64>,
    /// usou uma conexão que já estava aberta (não houve DNS, TCP nem TLS)
    pub conexao_reaproveitada: bool,
    /// ms desde o começo da chamada até o pedido estar todo enviado
    pub enviado_ms: Option<f64>,
    /// ms desde o começo da chamada até os cabeçalhos da resposta
    pub resposta_ms: Option<f64>,
    /// quando a tentativa terminou (deu certo, falhou ou foi cancelada)
    pub fim_ms: f64,
    pub status: Option<u16>,
    pub cabecalhos: Vec<(String, String)>,
    /// vazio = deu certo
    pub motivo: String,
    pub mensagem: String,
    /// o corpo do erro como o provedor mandou (sem a chave)
    pub corpo_erro: String,
    /// quanto o motor esperou antes de tentar de novo
    pub espera_ms: Option<f64>,
}

/// Uma falha de um provedor, já classificada.
#[derive(Debug, Clone)]
pub struct ErroOnline {
    pub status: u16,
    pub motivo: &'static str,
    pub mensagem: String,
}

impl ErroOnline {
    pub fn novo(status: u16, motivo: &'static str, mensagem: impl Into<String>) -> Self {
        Self { status, motivo, mensagem: mensagem.into() }
    }

    pub fn falha(&self, nome_provedor: &str) -> crate::saida::Falha {
        use ex::CodigoErro as C;
        let codigo = match self.motivo {
            "modelo_inexistente" => C::ModeloInexistente,
            "contexto" => C::ContextoExcedido,
            "pedido_recusado" => C::PedidoInvalido,
            "cancelado" => C::Cancelado,
            _ => C::ProvedorOnline,
        };
        let motivo = if self.motivo == "contexto" { "pedido_recusado" } else { self.motivo };
        crate::saida::Falha::nova(codigo, format!("{nome_provedor}: {}", self.mensagem)).com_motivo(motivo)
    }
}

fn agente() -> &'static ureq::Agent {
    static A: OnceLock<ureq::Agent> = OnceLock::new();
    A.get_or_init(|| {
        tempos::agente(
            ureq::Agent::config_builder()
                .http_status_as_error(false)
                .timeout_connect(Some(Duration::from_secs(15)))
                // os modelos que pensam podem demorar a mandar o 1º byte
                .timeout_recv_response(Some(Duration::from_secs(180)))
                // teto duro de uma resposta inteira (o ocioso entre linhas é conferido por quem lê)
                .timeout_recv_body(Some(Duration::from_secs(20 * 60)))
                .user_agent("motor-llm (EvMach)")
                .build(),
        )
    })
}

fn cabecalhos_de(r: &ureq::http::Response<ureq::Body>) -> Vec<(String, String)> {
    r.headers().iter().map(|(k, v)| (k.to_string(), String::from_utf8_lossy(v.as_bytes()).into_owned())).collect()
}

/// O corpo do pedido, anotando quando a última parte foi lida (= entregue à conexão).
struct CorpoMedido<'a> {
    resto: &'a [u8],
    fim: Option<Instant>,
}

impl std::io::Read for CorpoMedido<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = std::io::Read::read(&mut self.resto, buf)?;
        if self.resto.is_empty() {
            self.fim = Some(Instant::now());
        }
        Ok(n)
    }
}

fn retry_after(r: &ureq::http::Response<ureq::Body>) -> Option<f64> {
    r.headers().get("retry-after").and_then(|v| v.to_str().ok()).and_then(|v| v.trim().parse::<f64>().ok())
}

/// Como um pedido em fluxo se comporta. O das conversas é o padrão; a voz tem pressa e cobra por pedido.
#[derive(Clone, Copy)]
pub struct Modo {
    /// o content-type do pedido
    pub tipo: &'static str,
    /// o corpo da resposta é binário (áudio), não linhas
    pub binario: bool,
    /// repetições além da primeira
    pub tentativas: u32,
    /// só repete quando o provedor recusou claramente (429, 503): sem resposta, ele pode ter recebido e cobrado
    pub so_recusa: bool,
    /// o provedor pediu para esperar mais do que isto: desiste na hora
    pub espera_max: Duration,
    /// sem nada novo por este tempo (inclusive antes da resposta), desiste
    pub ocioso: Duration,
}

impl Modo {
    pub const CONVERSA: Modo = Modo {
        tipo: "application/json",
        binario: false,
        tentativas: TENTATIVAS,
        so_recusa: false,
        espera_max: Duration::from_secs(30),
        ocioso: OCIOSO,
    };
}

/// Dispara o pedido numa thread; as linhas (ou os bytes) chegam pelo canal.
fn disparar(req: Requisicao, modo: Modo) -> Receiver<Linha> {
    let (tx, rx) = mpsc::channel();
    let _ = std::thread::Builder::new().name("online http".into()).spawn(move || {
        tempos::comecar();
        let mut b = agente()
            .post(&req.url)
            .header("content-type", modo.tipo)
            // o tamanho vai declarado: sem ele, um corpo lido aos poucos sairia em pedaços (chunked)
            .header("content-length", req.corpo.len().to_string());
        for (k, v) in &req.cabecalhos {
            b = b.header(k.as_str(), v.as_str());
        }
        let mut corpo = CorpoMedido { resto: req.corpo.as_bytes(), fim: None };
        let r = b.send(ureq::SendBody::from_reader(&mut corpo));
        let (chegou, rede, enviado) = (Instant::now(), tempos::recolher(), corpo.fim);
        let r = match r {
            Ok(r) => r,
            Err(e) => {
                let _ = tx.send(Linha::Rede(e.to_string(), rede));
                return;
            }
        };
        let status = r.status().as_u16();
        let mut chegada = Chegada { status, espera: retry_after(&r), corpo: String::new(), cabecalhos: cabecalhos_de(&r), rede, enviado, chegou };
        if !(200..300).contains(&status) {
            chegada.corpo = r.into_body().with_config().limit(256 * 1024).read_to_string().unwrap_or_default();
            let _ = tx.send(Linha::Status(Box::new(chegada)));
            return;
        }
        if tx.send(Linha::Status(Box::new(chegada))).is_err() {
            return;
        }
        let mut leitor = std::io::BufReader::new(r.into_body().into_reader());
        if modo.binario {
            let mut buf = vec![0u8; 16 * 1024];
            loop {
                let fim = match std::io::Read::read(&mut leitor, &mut buf) {
                    Ok(0) => Linha::Fim,
                    Ok(n) => {
                        if tx.send(Linha::Bytes(buf[..n].to_vec(), Instant::now())).is_err() {
                            return;
                        }
                        continue;
                    }
                    Err(e) => Linha::Rede(e.to_string(), TemposRede::default()),
                };
                let _ = tx.send(fim);
                return;
            }
        }
        for linha in leitor.lines() {
            match linha {
                Ok(l) => {
                    // quem pediu foi embora (cancelou): solta a conexão
                    if tx.send(Linha::Dado(l, Instant::now())).is_err() {
                        return;
                    }
                }
                Err(e) => {
                    let _ = tx.send(Linha::Rede(e.to_string(), TemposRede::default()));
                    return;
                }
            }
        }
        let _ = tx.send(Linha::Fim);
    });
    rx
}

/// O fluxo aberto (status 2xx): as linhas do corpo, uma a uma.
pub struct Fluxo {
    rx: Receiver<Linha>,
    ultimo: Instant,
    ocioso: Duration,
}

/// O que `Fluxo::proxima` devolve.
pub enum Proxima {
    /// a linha e quando ela chegou
    Linha(String, Instant),
    /// um pedaço do corpo binário (`Modo::binario`)
    Bytes(Vec<u8>, Instant),
    Fim,
}

fn parou_de_responder(ocioso: Duration) -> ErroOnline {
    ErroOnline::novo(0, "tempo_esgotado", format!("o provedor parou de responder ({} s sem nada)", ocioso.as_secs()))
}

impl Fluxo {
    /// A próxima linha. Confere `cancelado` a cada 100 ms; erro de rede e ociosidade viram `ErroOnline`.
    pub fn proxima(&mut self, cancelado: &dyn Fn() -> bool) -> Result<Proxima, ErroOnline> {
        loop {
            if cancelado() {
                return Err(ErroOnline::novo(0, "cancelado", "pedido cancelado"));
            }
            match self.rx.recv_timeout(Duration::from_millis(100)) {
                Ok(Linha::Dado(l, quando)) => {
                    self.ultimo = Instant::now();
                    return Ok(Proxima::Linha(l, quando));
                }
                Ok(Linha::Bytes(b, quando)) => {
                    self.ultimo = Instant::now();
                    return Ok(Proxima::Bytes(b, quando));
                }
                Ok(Linha::Fim) | Err(RecvTimeoutError::Disconnected) => return Ok(Proxima::Fim),
                Ok(Linha::Rede(e, _)) => {
                    return Err(ErroOnline::novo(0, "rede", format!("a conexão caiu no meio da resposta ({})", segredos::mascarar(&e))));
                }
                Ok(Linha::Status(..)) => {}
                Err(RecvTimeoutError::Timeout) => {
                    if self.ultimo.elapsed() > self.ocioso {
                        return Err(parou_de_responder(self.ocioso));
                    }
                }
            }
        }
    }
}

/// Espera, conferindo o cancelamento. `false` = cancelado.
fn esperar(d: Duration, cancelado: &dyn Fn() -> bool) -> bool {
    let fim = Instant::now() + d;
    while Instant::now() < fim {
        if cancelado() {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50).min(fim.saturating_duration_since(Instant::now())));
    }
    !cancelado()
}

/// Abre o fluxo, repetindo as falhas passageiras. `chave` só serve para limpar as mensagens de erro; `inicio` é o
/// zero da linha do tempo. `ao_tentar` recebe cada tentativa assim que ela termina — a que deu certo também.
pub fn abrir(
    req: &Requisicao,
    chave: &str,
    inicio: Instant,
    cancelado: &dyn Fn() -> bool,
    ao_tentar: &mut dyn FnMut(Tentativa),
) -> Result<Fluxo, ErroOnline> {
    abrir_com(req, Modo::CONVERSA, chave, inicio, cancelado, ao_tentar)
}

/// `abrir`, com o modo do pedido.
pub fn abrir_com(
    req: &Requisicao,
    modo: Modo,
    chave: &str,
    inicio: Instant,
    cancelado: &dyn Fn() -> bool,
    ao_tentar: &mut dyn FnMut(Tentativa),
) -> Result<Fluxo, ErroOnline> {
    let desde = |t: Instant| t.saturating_duration_since(inicio).as_secs_f64() * 1000.0;
    let mut numero = 1;
    loop {
        let mut t = Tentativa { numero, inicio_ms: desde(Instant::now()), ..Default::default() };
        let com_rede = |t: &mut Tentativa, r: &TemposRede| {
            (t.dns_ms, t.tcp_ms, t.tls_ms) = (r.dns_ms, r.tcp_ms, r.tls_ms);
        };
        let (rx, disparado) = (disparar(req.clone(), modo), Instant::now());
        let r = loop {
            if cancelado() {
                t.fim_ms = desde(Instant::now());
                t.motivo = "cancelado".into();
                ao_tentar(t);
                return Err(ErroOnline::novo(0, "cancelado", "pedido cancelado"));
            }
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(Linha::Status(c)) => {
                    com_rede(&mut t, &c.rede);
                    t.conexao_reaproveitada = c.rede.tcp_ms.is_none();
                    t.enviado_ms = c.enviado.map(desde);
                    t.resposta_ms = Some(desde(c.chegou));
                    t.status = Some(c.status);
                    t.cabecalhos = segredos::cabecalhos(&c.cabecalhos);
                    if (200..300).contains(&c.status) {
                        break Ok(());
                    }
                    t.corpo_erro = limpar(&segredos::mascarar(&c.corpo), chave);
                    break Err((classificar(c.status, &c.corpo, chave), c.espera));
                }
                Ok(Linha::Rede(e, rede)) => {
                    com_rede(&mut t, &rede);
                    break Err((
                        ErroOnline::novo(0, "rede", format!("sem resposta do provedor ({}); confira a internet", limpar(&e, chave))),
                        None,
                    ));
                }
                Ok(_) | Err(RecvTimeoutError::Disconnected) => {
                    break Err((ErroOnline::novo(0, "rede", "a conexão fechou sem resposta"), None));
                }
                Err(RecvTimeoutError::Timeout) if disparado.elapsed() > modo.ocioso => break Err((parou_de_responder(modo.ocioso), None)),
                Err(RecvTimeoutError::Timeout) => {}
            }
        };
        t.fim_ms = desde(Instant::now());
        match r {
            Ok(()) => {
                ao_tentar(t);
                return Ok(Fluxo { rx, ultimo: Instant::now(), ocioso: modo.ocioso });
            }
            Err((e, espera)) => {
                t.motivo = e.motivo.into();
                t.mensagem = e.mensagem.clone();
                let pode = passageira(&e) && (!modo.so_recusa || matches!(e.status, 429 | 503));
                let demora = espera.is_some_and(|s| s > modo.espera_max.as_secs_f64()) && modo.so_recusa;
                if !pode || demora || numero > modo.tentativas {
                    ao_tentar(t);
                    return Err(e);
                }
                // 1 s, 2 s, 4 s (ou o que o provedor pedir, até 30 s)
                let d = espera.map(|s| Duration::from_secs_f64(s.clamp(0.0, 30.0))).unwrap_or(Duration::from_millis(1000 << (numero - 1)));
                t.espera_ms = Some(d.as_secs_f64() * 1000.0);
                ao_tentar(t);
                numero += 1;
                if !esperar(d, cancelado) {
                    return Err(ErroOnline::novo(0, "cancelado", "pedido cancelado"));
                }
            }
        }
    }
}

/// Vale repetir? Limite de taxa, provedor fora/sobrecarregado e rede. Cota e chave, não.
fn passageira(e: &ErroOnline) -> bool {
    matches!(e.motivo, "limite_taxa" | "provedor_fora" | "rede")
}

/// O corpo de um pedido que não é em fluxo.
#[derive(Clone)]
pub struct CorpoHttp {
    pub bytes: std::sync::Arc<Vec<u8>>,
    /// o content-type; vazio = sem corpo
    pub tipo: String,
}

impl CorpoHttp {
    pub fn nenhum() -> Self {
        Self { bytes: Default::default(), tipo: String::new() }
    }
}

pub struct RespostaHttp {
    pub status: u16,
    pub corpo: Vec<u8>,
}

/// Um pedido comum (sem fluxo), numa thread própria para o cancelamento valer na hora. Repete as falhas passageiras
/// como `abrir` — mas um POST só se repete quando o provedor recusou claramente (429, 503): sem resposta, ele pode ter
/// recebido, e repetir criaria (e cobraria) duas vezes.
#[allow(clippy::too_many_arguments)]
pub fn pedir(
    metodo: &str,
    url: &str,
    cabecalhos: &[(String, String)],
    corpo: &CorpoHttp,
    chave: &str,
    inicio: Instant,
    limite: u64,
    cancelado: &dyn Fn() -> bool,
    ao_tentar: &mut dyn FnMut(Tentativa),
) -> Result<RespostaHttp, ErroOnline> {
    let desde = |t: Instant| t.saturating_duration_since(inicio).as_secs_f64() * 1000.0;
    let mut numero = 1;
    loop {
        let mut t = Tentativa { numero, inicio_ms: desde(Instant::now()), ..Default::default() };
        let (tx, rx) = mpsc::channel();
        let mut b = ureq::http::Request::builder().method(metodo).uri(url);
        for (k, v) in cabecalhos {
            b = b.header(k.as_str(), v.as_str());
        }
        let corpo = corpo.clone();
        let _ = std::thread::Builder::new().name("online http".into()).spawn(move || {
            tempos::comecar();
            let r = if corpo.tipo.is_empty() {
                b.body(()).map_err(ureq::Error::from).and_then(|q| agente().run(q))
            } else {
                b.header("content-type", corpo.tipo.as_str()).body(corpo.bytes.as_slice()).map_err(ureq::Error::from).and_then(|q| agente().run(q))
            };
            let chegou = Instant::now();
            let rede = tempos::recolher();
            let r = r.map_err(|e| e.to_string()).and_then(|r| {
                let (status, espera, cab) = (r.status().as_u16(), retry_after(&r), cabecalhos_de(&r));
                let bytes = r.into_body().with_config().limit(limite).read_to_vec().map_err(|e| e.to_string())?;
                Ok((status, espera, cab, bytes))
            });
            let _ = tx.send((r, rede, chegou));
        });
        let resposta = loop {
            if cancelado() {
                t.fim_ms = desde(Instant::now());
                t.motivo = "cancelado".into();
                ao_tentar(t);
                return Err(ErroOnline::novo(0, "cancelado", "pedido cancelado"));
            }
            match rx.recv_timeout(Duration::from_millis(50)) {
                Ok(r) => break Some(r),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break None,
            }
        };
        t.fim_ms = desde(Instant::now());
        let sem_resposta = |m: &str| ErroOnline::novo(0, "rede", format!("sem resposta do provedor ({}); confira a internet", limpar(&segredos::mascarar(m), chave)));
        let (e, espera) = match resposta {
            None => (sem_resposta("a conexão fechou"), None),
            Some((r, rede, chegou)) => {
                (t.dns_ms, t.tcp_ms, t.tls_ms) = (rede.dns_ms, rede.tcp_ms, rede.tls_ms);
                match r {
                    Err(m) => (sem_resposta(&m), None),
                    Ok((status, espera, cab, bytes)) => {
                        t.conexao_reaproveitada = rede.tcp_ms.is_none();
                        t.resposta_ms = Some(desde(chegou));
                        t.status = Some(status);
                        t.cabecalhos = segredos::cabecalhos(&cab);
                        if (200..300).contains(&status) {
                            ao_tentar(t);
                            return Ok(RespostaHttp { status, corpo: bytes });
                        }
                        let texto: String = String::from_utf8_lossy(&bytes).chars().take(64 * 1024).collect();
                        t.corpo_erro = limpar(&segredos::mascarar(&texto), chave);
                        (classificar(status, &texto, chave), espera)
                    }
                }
            }
        };
        t.motivo = e.motivo.into();
        t.mensagem = e.mensagem.clone();
        let pode = if metodo == "POST" { matches!(e.status, 429 | 503) && passageira(&e) } else { passageira(&e) };
        if !pode || numero > TENTATIVAS {
            ao_tentar(t);
            return Err(e);
        }
        let d = espera.map(|s| Duration::from_secs_f64(s.clamp(0.0, 30.0))).unwrap_or(Duration::from_millis(1000 << (numero - 1)));
        t.espera_ms = Some(d.as_secs_f64() * 1000.0);
        ao_tentar(t);
        numero += 1;
        if !esperar(d, cancelado) {
            return Err(ErroOnline::novo(0, "cancelado", "pedido cancelado"));
        }
    }
}

/// GET que devolve JSON (lista de modelos). Sem repetição: é só para a tela e para conferir na carga.
pub fn obter_json(url: &str, cabecalhos: &[(String, String)], chave: &str) -> Result<Value, ErroOnline> {
    let mut b = agente().get(url);
    for (k, v) in cabecalhos {
        b = b.header(k.as_str(), v.as_str());
    }
    let r = b.call().map_err(|e| {
        ErroOnline::novo(0, "rede", format!("sem resposta do provedor ({}); confira a internet", limpar(&e.to_string(), chave)))
    })?;
    let s = r.status().as_u16();
    let corpo = r.into_body().with_config().limit(32 * 1024 * 1024).read_to_string().unwrap_or_default();
    if !(200..300).contains(&s) {
        return Err(classificar(s, &corpo, chave));
    }
    serde_json::from_str(&corpo).map_err(|e| ErroOnline::novo(s, "provedor", format!("resposta que não é JSON ({e})")))
}

/// O texto de erro que o provedor mandou (`error.message` nas duas famílias; às vezes uma lista).
fn mensagem_do_corpo(corpo: &str) -> (String, String) {
    let v: Value = serde_json::from_str(corpo).unwrap_or(Value::Null);
    let v = if let Value::Array(a) = &v { a.first().cloned().unwrap_or(Value::Null) } else { v };
    let e = &v["error"];
    let msg = e["message"]
        .as_str()
        .or_else(|| v["message"].as_str())
        .or_else(|| e.as_str())
        // ElevenLabs: {"detail": {"code", "message"}} ou {"detail": "…"}
        .or_else(|| v["detail"]["message"].as_str())
        .or_else(|| v["detail"].as_str())
        .map(String::from)
        .unwrap_or_else(|| corpo.chars().take(300).collect());
    let tipo = e["type"].as_str().or_else(|| e["code"].as_str()).or_else(|| e["status"].as_str()).or_else(|| v["detail"]["code"].as_str()).unwrap_or_default().to_string();
    (msg, tipo)
}

/// Status HTTP + corpo → motivo e frase para o usuário.
pub fn classificar(status: u16, corpo: &str, chave: &str) -> ErroOnline {
    let (msg, tipo) = mensagem_do_corpo(corpo);
    let msg = limpar(msg.trim(), chave);
    let baixo = format!("{tipo} {msg}").to_ascii_lowercase();
    let (motivo, frase): (&'static str, String) = match status {
        // a ElevenLabs responde 401 também quando os créditos acabam
        401 if baixo.contains("quota_exceeded") || baixo.contains("insufficient_credits") => ("cota", "os créditos da conta do provedor acabaram".into()),
        401 => ("chave_invalida", "o provedor recusou a chave (confira se foi copiada inteira e se ainda vale)".into()),
        403 => ("chave_invalida", "a chave não tem permissão para isto (conta, projeto ou região)".into()),
        402 => ("cota", "sem crédito na conta do provedor".into()),
        404 => ("modelo_inexistente", "o provedor não conhece este modelo (ou ele não está liberado para a sua conta)".into()),
        408 | 504 => ("tempo_esgotado", "o provedor demorou demais para responder".into()),
        413 => ("contexto", "a conversa ficou grande demais para o modelo".into()),
        429 if baixo.contains("quota") || baixo.contains("billing") || baixo.contains("credit") || baixo.contains("balance") => {
            ("cota", "a cota ou o limite de gastos da conta acabou".into())
        }
        429 => ("limite_taxa", "limite de pedidos por minuto do provedor (o motor tentou de novo e não deu)".into()),
        400 | 422 if baixo.contains("context") || baixo.contains("too long") || baixo.contains("maximum") && baixo.contains("token") => {
            ("contexto", "a conversa passou do contexto do modelo: feche a sessão ou abra outra".into())
        }
        400 | 422
            if baixo.contains("model")
                && (baixo.contains("not found") || baixo.contains("does not exist") || baixo.contains("invalid model")) =>
        {
            ("modelo_inexistente", "o provedor não conhece este modelo".into())
        }
        400 | 422 if baixo.contains("credit") || baixo.contains("billing") || baixo.contains("spend") => {
            ("cota", "a cota ou o limite de gastos da conta acabou".into())
        }
        400 | 422 => ("pedido_recusado", "o provedor recusou o pedido".into()),
        500 | 502 | 503 | 529 => {
            ("provedor_fora", "o provedor está fora do ar ou sobrecarregado (o motor tentou de novo e não deu)".into())
        }
        _ => ("provedor", format!("o provedor respondeu {status}")),
    };
    let mensagem = if msg.is_empty() { frase } else { format!("{frase} — {status}: {msg}") };
    ErroOnline::novo(status, motivo, mensagem)
}

/// Tira de um texto a chave e qualquer coisa com cara de chave de API (`sk-…`, `xai-…`, `nvapi-…`, `AIza…`).
pub fn limpar(texto: &str, chave: &str) -> String {
    let mut t = if chave.len() >= 6 { texto.replace(chave, "***") } else { texto.to_string() };
    for prefixo in ["sk-ant-", "sk-or-", "sk-proj-", "sk-", "xai-", "nvapi-", "AIza", "tsk_", "msy_", "r8_", "hf_", "Bearer "] {
        let mut saida = String::with_capacity(t.len());
        let mut resto = t.as_str();
        while let Some(i) = resto.find(prefixo) {
            saida.push_str(&resto[..i]);
            // no meio de uma palavra ("risk-…") não é uma chave
            if saida.ends_with(|c: char| c.is_alphanumeric()) {
                saida.push_str(&resto[i..i + prefixo.len()]);
                resto = &resto[i + prefixo.len()..];
                continue;
            }
            let depois = &resto[i + prefixo.len()..];
            let n =
                depois.find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '*' || c == '.')).unwrap_or(depois.len());
            if n >= 8 {
                saida.push_str(prefixo);
                saida.push_str("***");
            } else {
                saida.push_str(&resto[i..i + prefixo.len() + n]);
            }
            resto = &depois[n..];
        }
        saida.push_str(resto);
        t = saida;
    }
    t
}

/// As linhas de um fluxo SSE → (evento, dado). Linhas `data:` seguidas se juntam; linha vazia entrega.
#[derive(Default)]
pub struct Sse {
    evento: String,
    dados: Vec<String>,
}

impl Sse {
    pub fn empurrar(&mut self, linha: &str) -> Option<(String, String)> {
        let linha = linha.strip_suffix('\r').unwrap_or(linha);
        if linha.is_empty() {
            return self.soltar();
        }
        if linha.starts_with(':') {
            return None; // comentário (o OpenRouter manda ": OPENROUTER PROCESSING")
        }
        let (campo, valor) = linha.split_once(':').unwrap_or((linha, ""));
        let valor = valor.strip_prefix(' ').unwrap_or(valor);
        match campo {
            "event" => self.evento = valor.to_string(),
            "data" => self.dados.push(valor.to_string()),
            _ => {}
        }
        None
    }

    /// O que sobrou quando o fluxo fechou sem a linha vazia final.
    pub fn soltar(&mut self) -> Option<(String, String)> {
        if self.dados.is_empty() {
            self.evento.clear();
            return None;
        }
        let d = self.dados.join("\n");
        self.dados.clear();
        Some((std::mem::take(&mut self.evento), d))
    }
}
