//! Um programa de fora usando o motor pelo gRPC — o que o modbridge (ou qualquer cliente) faz. Conecta no app
//! que está rodando (pipe nomeado; `--tcp` para TCP) e exercita, contra o modelo padrão: texto em streaming,
//! imagem (PNG), JSON por esquema, chamada de ferramenta e sessão ao vivo. Uma linha por verificação
//! (`OK`/`FALHOU`) e o código de saída ≠ 0 se alguma falhar. A validação do app (`ferramentas/validar-app.mjs`)
//! roda este cliente.
//!
//!   cargo run --release -p nucleo --example cliente_externo -- [--pipe \\.\pipe\motor-llm | --tcp 127.0.0.1:47950]
//!                                                              [--imagem caminho.png]

use protocolo::externo as ex;
use protocolo::externo::motor_client::MotorClient;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
use tokio_stream::StreamExt;
use tokio_stream::wrappers::UnboundedReceiverStream;
use tonic::transport::{Channel, Endpoint};

type Cliente = MotorClient<Channel>;

fn texto(t: &str) -> ex::Parte {
    ex::Parte { tipo: Some(ex::parte::Tipo::Texto(t.into())) }
}

fn guloso(max: u32) -> Option<ex::Parametros> {
    Some(ex::Parametros { max_tokens: Some(max), temperatura: Some(0.0), detalhe: Some(ex::Detalhe::Nenhum as i32), ..Default::default() })
}

async fn conectar(pipe: &str, tcp: Option<&str>) -> anyhow::Result<Cliente> {
    let canal = match tcp {
        Some(t) => Endpoint::from_shared(format!("http://{t}"))?.connect().await?,
        None => {
            let caminho = pipe.to_string();
            Endpoint::from_static("http://motor-llm.pipe")
                .connect_with_connector(tower::service_fn(move |_| {
                    let caminho = caminho.clone();
                    async move {
                        let p = tokio::net::windows::named_pipe::ClientOptions::new().open(&caminho)?;
                        Ok::<_, std::io::Error>(hyper_util::rt::TokioIo::new(p))
                    }
                }))
                .await?
        }
    };
    Ok(MotorClient::new(canal).max_decoding_message_size(64 << 20).max_encoding_message_size(64 << 20))
}

/// Uma pergunta avulsa em streaming → (texto, ms até o 1º pedaço no cliente, métricas).
async fn perguntar(c: &mut Cliente, partes: Vec<ex::Parte>, parametros: Option<ex::Parametros>) -> anyhow::Result<(String, f64, ex::Metricas)> {
    let t = Instant::now();
    let mut f = c.gerar(ex::PedidoGerar { mensagens: vec![ex::Mensagem { papel: "user".into(), partes }], parametros, ..Default::default() }).await?.into_inner();
    let mut primeiro = None;
    while let Some(ev) = f.next().await {
        match ev?.tipo {
            Some(ex::evento_geracao::Tipo::Delta(_)) => {
                primeiro.get_or_insert(t.elapsed().as_secs_f64() * 1000.0);
            }
            Some(ex::evento_geracao::Tipo::Fim(fim)) => return Ok((fim.texto, primeiro.unwrap_or(0.0), fim.metricas.unwrap_or_default())),
            Some(ex::evento_geracao::Tipo::Erro(e)) => anyhow::bail!("{} ({:?})", e.mensagem, ex::CodigoErro::try_from(e.codigo)),
            _ => {}
        }
    }
    anyhow::bail!("o fluxo terminou sem fim")
}

struct Canal {
    tx: mpsc::UnboundedSender<ex::DoCliente>,
    rx: tonic::Streaming<ex::DoMotor>,
}

impl Canal {
    async fn abrir(c: &mut Cliente) -> anyhow::Result<Self> {
        let (tx, rx) = mpsc::unbounded_channel();
        let rx = c.canal(UnboundedReceiverStream::new(rx)).await?.into_inner();
        let k = Self { tx, rx };
        k.mandar(ex::do_cliente::Conteudo::Ola(ex::Ola { cliente: "cliente-externo (validação)".into(), versao_protocolo: ex::VERSAO_PROTOCOLO }));
        Ok(k)
    }
    fn mandar(&self, m: ex::do_cliente::Conteudo) {
        let _ = self.tx.send(ex::DoCliente { conteudo: Some(m) });
    }
    /// A próxima mensagem relevante (pula avisos de estado, fila, deltas e o bem-vindo).
    async fn proxima(&mut self) -> anyhow::Result<ex::do_motor::Conteudo> {
        loop {
            let m = tokio::time::timeout(Duration::from_secs(180), self.rx.next()).await?.ok_or_else(|| anyhow::anyhow!("o canal fechou"))??;
            match m.conteudo {
                Some(ex::do_motor::Conteudo::Erro(e)) => anyhow::bail!("{}", e.mensagem),
                Some(
                    ex::do_motor::Conteudo::EstadoModelo(_)
                    | ex::do_motor::Conteudo::PosicaoFila(_)
                    | ex::do_motor::Conteudo::Delta(_)
                    | ex::do_motor::Conteudo::BemVindo(_)
                    | ex::do_motor::Conteudo::Pong(_),
                )
                | None => {}
                Some(c) => return Ok(c),
            }
        }
    }
}

fn quadro(rgb: [u8; 3], t_ms: f64) -> ex::Parte {
    let dados: Vec<u8> = std::iter::repeat_n([rgb[2], rgb[1], rgb[0], 255], 320 * 240).flatten().collect(); // BGRA, como a memória compartilhada
    let img = ex::Imagem { dados: Some(ex::imagem::Dados::Pixels(ex::Pixels { largura: 320, altura: 240, passo: 320 * 4, formato: ex::FormatoPixel::Bgra8 as i32, dados })), orcamento_tokens: 0 };
    ex::Parte { tipo: Some(ex::parte::Tipo::Quadro(ex::QuadroVideo { imagem: Some(img), t_ms })) }
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let valor = |nome: &str| args.iter().position(|a| a == nome).and_then(|i| args.get(i + 1)).cloned();
    let pipe = valor("--pipe").unwrap_or_else(|| r"\\.\pipe\motor-llm".into());
    let tcp = valor("--tcp");
    let imagem = valor("--imagem");
    let mut falhas = 0;
    let mut registrar = |nome: &str, ok: bool, detalhe: String| {
        println!("{} {nome} — {detalhe}", if ok { "OK    " } else { "FALHOU" });
        falhas += usize::from(!ok);
    };

    let mut c = match conectar(&pipe, tcp.as_deref()).await {
        Ok(c) => c,
        Err(e) => {
            println!("FALHOU conectar — {e:#}");
            std::process::exit(2);
        }
    };
    // saúde
    match c.saude(ex::Vazio {}).await {
        Ok(s) => {
            let s = s.into_inner();
            registrar("saúde", s.versao_protocolo == ex::VERSAO_PROTOCOLO, format!("protocolo v{} · por {}", s.versao_protocolo, tcp.as_deref().unwrap_or(&pipe)));
        }
        Err(e) => registrar("saúde", false, e.message().into()),
    }

    // texto em streaming
    match perguntar(&mut c, vec![texto("Qual é a capital do Brasil? Responda numa frase.")], guloso(32)).await {
        Ok((t, primeiro, m)) => registrar(
            "texto em streaming",
            t.contains("Brasília"),
            format!(
                "{t:?} · 1º pedaço no cliente {primeiro:.0} ms · TTFT {:.0} ms · resposta completa {:.0} ms · {:.0} tok/s · {}",
                m.ttft_ms, m.total_ms, m.decode_tok_s, m.dispositivo
            ),
        ),
        Err(e) => registrar("texto em streaming", false, format!("{e:#}")),
    }

    // imagem (PNG)
    if let Some(caminho) = &imagem {
        match std::fs::read(caminho) {
            Ok(png) => {
                let partes = vec![ex::Parte { tipo: Some(ex::parte::Tipo::Imagem(ex::Imagem { dados: Some(ex::imagem::Dados::Codificada(png)), orcamento_tokens: 0 })) }, texto("Descreva a imagem em uma frase.")];
                match perguntar(&mut c, partes, guloso(40)).await {
                    Ok((t, _, m)) => registrar("imagem (PNG)", t.to_lowercase().contains("casa"), format!("{t:?} · TTFT {:.0} ms com a torre de visão", m.ttft_ms)),
                    Err(e) => registrar("imagem (PNG)", false, format!("{e:#}")),
                }
            }
            Err(e) => registrar("imagem (PNG)", false, format!("{caminho}: {e}")),
        }
    }

    // JSON por esquema
    let esquema = r#"{"type":"object","properties":{"acao":{"enum":["atacar","fugir","conversar"]},"fala":{"type":"string","maxLength":80}},"required":["acao","fala"],"additionalProperties":false}"#;
    let par = Some(ex::Parametros { max_tokens: Some(80), temperatura: Some(0.8), semente: Some(7), esquema_json: esquema.into(), ..Default::default() });
    match perguntar(&mut c, vec![texto("Você é um guarda e um estranho se aproxima do portão à noite. O que você faz?")], par).await {
        Ok((t, _, _)) => {
            let v: Option<serde_json::Value> = serde_json::from_str(&t).ok();
            let ok = v.as_ref().is_some_and(|v| matches!(v["acao"].as_str(), Some("atacar" | "fugir" | "conversar")) && v["fala"].is_string());
            registrar("JSON por esquema", ok, t);
        }
        Err(e) => registrar("JSON por esquema", false, format!("{e:#}")),
    }

    // chamada de ferramenta: pede → o programa executa → o modelo responde com o resultado
    let r: anyhow::Result<String> = async {
        let mut k = Canal::abrir(&mut c).await?;
        let clima = ex::Ferramenta {
            nome: "clima".into(),
            descricao: "Consulta o tempo agora numa cidade.".into(),
            parametros_json: r#"{"type":"object","properties":{"cidade":{"type":"string"}},"required":["cidade"]}"#.into(),
        };
        k.mandar(ex::do_cliente::Conteudo::AbrirSessao(ex::AbrirSessao { sessao_id: "externo-agente".into(), ferramentas: vec![clima], parametros: guloso(80), ..Default::default() }));
        k.mandar(ex::do_cliente::Conteudo::Gerar(ex::Gerar { pedido_id: "f1".into(), sessao_id: "externo-agente".into(), partes: vec![texto("Como está o tempo em Recife agora?")], ..Default::default() }));
        let mut chamada = None;
        loop {
            match k.proxima().await? {
                ex::do_motor::Conteudo::ChamadaFerramenta(ch) => chamada = Some(ch),
                ex::do_motor::Conteudo::Fim(f) if f.pedido_id == "f1" => break,
                _ => {}
            }
        }
        let ch = chamada.ok_or_else(|| anyhow::anyhow!("o modelo não chamou a ferramenta"))?;
        let args = ch.argumentos_json.clone();
        let resultado = ex::ResultadoFerramenta { chamada_id: ch.chamada_id, nome: ch.nome, conteudo: r#"{"temperatura_c": 29, "condicao": "sol"}"#.into() };
        k.mandar(ex::do_cliente::Conteudo::Gerar(ex::Gerar {
            pedido_id: "f2".into(),
            sessao_id: "externo-agente".into(),
            partes: vec![ex::Parte { tipo: Some(ex::parte::Tipo::ResultadoFerramenta(resultado)) }],
            ..Default::default()
        }));
        loop {
            if let ex::do_motor::Conteudo::Fim(f) = k.proxima().await?
                && f.pedido_id == "f2"
            {
                anyhow::ensure!(f.texto.contains("29"), "a resposta não usou o resultado: {:?}", f.texto);
                return Ok(format!("clima {args} → {:?}", f.texto));
            }
        }
    }
    .await;
    match r {
        Ok(d) => registrar("chamada de ferramenta", true, d),
        Err(e) => registrar("chamada de ferramenta", false, format!("{e:#}")),
    }

    // sessão ao vivo: quadros BGRA empurrados, janela de 2, pergunta sobre o último
    let r: anyhow::Result<String> = async {
        let mut k = Canal::abrir(&mut c).await?;
        k.mandar(ex::do_cliente::Conteudo::AbrirSessao(ex::AbrirSessao {
            sessao_id: "externo-ao-vivo".into(),
            parametros: guloso(12),
            ao_vivo: Some(ex::AoVivo { max_quadros: 2, ..Default::default() }),
            ..Default::default()
        }));
        let mut ms = Vec::new();
        for (i, cor) in [[220, 20, 20], [20, 180, 40], [20, 40, 220]].into_iter().enumerate() {
            k.mandar(ex::do_cliente::Conteudo::Adicionar(ex::Adicionar { pedido_id: format!("q{i}"), sessao_id: "externo-ao-vivo".into(), partes: vec![quadro(cor, i as f64 * 1000.0)], ..Default::default() }));
            loop {
                if let ex::do_motor::Conteudo::Adicionado(a) = k.proxima().await? {
                    ms.push(format!("{:.0}", a.ms));
                    break;
                }
            }
        }
        k.mandar(ex::do_cliente::Conteudo::Gerar(ex::Gerar { pedido_id: "v1".into(), sessao_id: "externo-ao-vivo".into(), partes: vec![texto("Qual é a cor do último quadro? Uma palavra.")], ..Default::default() }));
        loop {
            if let ex::do_motor::Conteudo::Fim(f) = k.proxima().await? {
                anyhow::ensure!(f.texto.to_lowercase().contains("azul"), "último quadro azul, veio {:?}", f.texto);
                let m = f.metricas.unwrap_or_default();
                return Ok(format!("{:?} · quadros processados em {} ms · TTFT da pergunta {:.0} ms", f.texto, ms.join("/"), m.ttft_ms));
            }
        }
    }
    .await;
    match r {
        Ok(d) => registrar("sessão ao vivo (quadros BGRA)", true, d),
        Err(e) => registrar("sessão ao vivo (quadros BGRA)", false, format!("{e:#}")),
    }

    std::process::exit(i32::from(falhas > 0));
}
