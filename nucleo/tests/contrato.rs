#![allow(non_snake_case)] // QWEN: o nome do modelo do roteiro (constante na origem)
//! O contrato externo (`motorllm.v1`) de ponta a ponta: um cliente gRPC de verdade contra o motor rodando no
//! próprio teste, com um modelo real (Qwen3.5-0.8B na CPU, que é o mais rápido).
//!
//! Modelos: `MOTOR_MODELOS` (padrão `../portable/dados/modelos`). Sem o modelo lá, o teste é pulado (aparece como ignored, com o motivo).
//! `MOTOR_TESTE_MODELO` (padrão Qwen3.5-0.8B) e `MOTOR_TESTE_DISPOSITIVO` (padrão cpu; ex.: gpu:0) rodam o
//! mesmo roteiro com outro modelo/placa.

#[path = "../../motor/tests/comum/pular.rs"]
mod pular;

use hyper_util::rt::TokioIo;
use nucleo::config::{Config, ConfigModelo, Dados, Residencia};
use protocolo::externo as ex;
use protocolo::externo::motor_client::MotorClient;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_stream::StreamExt;
use tokio_stream::wrappers::UnboundedReceiverStream;
use tonic::transport::{Channel, Endpoint};

fn modelo_teste() -> String {
    std::env::var("MOTOR_TESTE_MODELO").unwrap_or_else(|_| "Qwen3.5-0.8B".into())
}

fn pasta_modelos() -> PathBuf {
    std::env::var("MOTOR_MODELOS").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../portable/dados/modelos"))
}

struct Motor {
    nucleo: Arc<nucleo::Nucleo>,
    tcp: String,
    pipe: String,
}

async fn subir() -> Motor {
    let modelos = pasta_modelos();
    let qwen = modelo_teste();
    let disp = std::env::var("MOTOR_TESTE_DISPOSITIVO").unwrap_or_else(|_| "cpu".into());
    let dados = std::env::temp_dir().join(format!("motor-llm-teste-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dados);
    let dados = Dados::resolver(Some(dados)).unwrap();
    let mut cfg = Config { pasta_modelos: modelos.canonicalize().unwrap().to_string_lossy().into(), modelo_padrao: qwen.clone(), ..Config::default() };
    cfg.modelos.clear();
    let residencia = if disp == "cpu" { Residencia::Ram } else { Residencia::Vram };
    cfg.modelos.insert(qwen.clone(), ConfigModelo { dispositivo: disp, residencia, pre_carregar: false, ..ConfigModelo::default() });
    dados.gravar_config(&cfg).unwrap();
    let nucleo = nucleo::Nucleo::iniciar(dados).unwrap();
    let pipe = format!("motor-llm-teste-{}", std::process::id());
    let acessos = nucleo::transporte::abrir(nucleo.clone(), "127.0.0.1:0", &pipe).await.unwrap();
    let tcp = format!("http://{}", acessos.tcp.unwrap());
    std::mem::forget(acessos); // vivos até o fim do processo de teste
    Motor { nucleo, tcp, pipe }
}

async fn cliente(m: &Motor) -> MotorClient<Channel> {
    MotorClient::new(Endpoint::from_shared(m.tcp.clone()).unwrap().connect().await.unwrap())
        .max_decoding_message_size(64 << 20)
        .max_encoding_message_size(64 << 20)
}

/// Um canal aberto: manda pelo `tx`, lê pelo `rx`.
struct Canal {
    tx: mpsc::UnboundedSender<ex::DoCliente>,
    rx: tonic::Streaming<ex::DoMotor>,
}

impl Canal {
    async fn abrir(c: &mut MotorClient<Channel>, nome: &str) -> Canal {
        let (tx, rx) = mpsc::unbounded_channel();
        let rx = c.canal(UnboundedReceiverStream::new(rx)).await.unwrap().into_inner();
        let canal = Canal { tx, rx };
        canal.mandar(ex::do_cliente::Conteudo::Ola(ex::Ola { cliente: nome.into(), versao_protocolo: 1 }));
        canal
    }

    fn mandar(&self, c: ex::do_cliente::Conteudo) {
        self.tx.send(ex::DoCliente { conteudo: Some(c) }).unwrap();
    }

    /// Próxima mensagem que não é estado de modelo (esses chegam a qualquer momento).
    async fn proxima(&mut self) -> ex::do_motor::Conteudo {
        loop {
            let m = tokio::time::timeout(Duration::from_secs(300), self.rx.next()).await.expect("o motor não respondeu em 5 min").expect("canal fechou").unwrap();
            match m.conteudo.unwrap() {
                ex::do_motor::Conteudo::EstadoModelo(_) | ex::do_motor::Conteudo::BemVindo(_) => continue,
                c => return c,
            }
        }
    }

    /// Gera e junta tudo: (texto dos deltas fora do raciocínio, fim, posições na fila vistas).
    async fn gerar(&mut self, g: ex::Gerar) -> (String, ex::Fim, Vec<u32>) {
        let id = g.pedido_id.clone();
        self.mandar(ex::do_cliente::Conteudo::Gerar(g));
        let (mut texto, mut fila) = (String::new(), Vec::new());
        loop {
            match self.proxima().await {
                ex::do_motor::Conteudo::Delta(d) if d.pedido_id == id => {
                    if !d.pensamento {
                        texto.push_str(&d.texto);
                    }
                }
                ex::do_motor::Conteudo::PosicaoFila(p) if p.pedido_id == id => fila.push(p.posicao),
                ex::do_motor::Conteudo::Fim(f) if f.pedido_id == id => return (texto, f, fila),
                ex::do_motor::Conteudo::Erro(e) => panic!("erro inesperado: {e:?}"),
                _ => {}
            }
        }
    }

    async fn esperar_erro(&mut self) -> ex::Erro {
        loop {
            if let ex::do_motor::Conteudo::Erro(e) = self.proxima().await {
                return e;
            }
        }
    }
}

fn texto(t: &str) -> ex::Parte {
    ex::Parte { tipo: Some(ex::parte::Tipo::Texto(t.into())) }
}

fn guloso(max: u32) -> Option<ex::Parametros> {
    Some(ex::Parametros { max_tokens: Some(max), temperatura: Some(0.0), ..Default::default() })
}

async fn contrato_ponta_a_ponta() {
    nucleo::preparar_processo();
    let m = subir().await;
    let qwen = modelo_teste();
    let QWEN = qwen.as_str();
    let mut c = cliente(&m).await;

    // 1) o motor conhece o modelo, ainda fora da memória
    let lista = c.modelos(ex::Vazio {}).await.unwrap().into_inner();
    let qwen = lista.modelos.iter().find(|x| x.nome == QWEN).expect("modelo na lista");
    assert_eq!(qwen.situacao, ex::Situacao::NoDisco as i32, "começa no disco");
    assert!(qwen.capacidades.as_ref().unwrap().texto);
    let enxerga = qwen.capacidades.as_ref().unwrap().imagem;
    assert_eq!(qwen.precisao, "q8", "Q8 é o padrão");
    let saude = c.saude(ex::Vazio {}).await.unwrap().into_inner();
    // o motor fala a v3 (online, docs/ONLINE.md; v2 trouxe Escolher e aprendizado); este cliente se apresenta como v1 e tudo segue igual
    assert_eq!(saude.versao_protocolo, ex::VERSAO_PROTOCOLO);

    // 2) canal + sessão: o system é processado na abertura (e o modelo carrega sozinho)
    let mut canal = Canal::abrir(&mut c, "teste-contrato").await;
    canal.mandar(ex::do_cliente::Conteudo::AbrirSessao(ex::AbrirSessao {
        pedido_id: "a1".into(),
        sessao_id: "conversa".into(),
        system: "Responda em português, numa frase curta.".into(),
        parametros: guloso(24),
        ..Default::default()
    }));
    let aberta = match canal.proxima().await {
        ex::do_motor::Conteudo::SessaoAberta(s) => s,
        outro => panic!("esperava SessaoAberta, veio {outro:?}"),
    };
    assert_eq!(aberta.sessao_id, "conversa");
    assert!(aberta.tokens_no_contexto > 0, "o system já está no KV");

    // 3) primeira pergunta: deltas em fluxo, e o texto dos deltas é a resposta do fim
    let relogio = std::time::Instant::now();
    let (t1, f1, _) = canal.gerar(ex::Gerar { pedido_id: "g1".into(), sessao_id: "conversa".into(), partes: vec![texto("Qual é a capital do Brasil?")], ..Default::default() }).await;
    let no_cliente_ms = relogio.elapsed().as_secs_f64() * 1000.0;
    let m1 = f1.metricas.clone().unwrap();
    println!("turno 1: {:?} · {m1:?}", f1.texto);
    assert!(!f1.texto.is_empty(), "respondeu algo");
    assert_eq!(t1.trim(), f1.texto, "os deltas formam a resposta");
    assert!(m1.tokens_reusados > 0, "o system não foi reprocessado");
    assert!(m1.ttft_ms > 0.0 && m1.decode_tok_s > 0.0);
    // até a resposta completa: depois do 1º token, cobre fila + prefill + decode e cabe no que o cliente esperou
    assert!(m1.total_ms > m1.ttft_ms, "total {} ≤ 1º token {}", m1.total_ms, m1.ttft_ms);
    assert!(m1.total_ms + 1.0 >= m1.espera_fila_ms + m1.prefill_ms + m1.decode_ms, "o total não cobre as etapas: {m1:?}");
    assert!(m1.total_ms <= no_cliente_ms + 1.0, "o motor contou mais ({}) do que o cliente esperou ({no_cliente_ms})", m1.total_ms);

    // 4) segundo turno: reaproveita o KV da conversa
    let (_, f2, _) = canal.gerar(ex::Gerar { pedido_id: "g2".into(), sessao_id: "conversa".into(), partes: vec![texto("E da França?")], ..Default::default() }).await;
    let m2 = f2.metricas.clone().unwrap();
    println!("turno 2: {:?} · reusados {} de {}", f2.texto, m2.tokens_reusados, m2.tokens_prompt);
    // o Qwen é recorrente (regra delta): não corta o KV; recomeça do instantâneo no fim da pergunta 1. O que
    // sobra para processar é o turno do assistente (o template o reescreve sem o <think>) + a pergunta nova.
    assert!(m2.tokens_reusados >= m1.tokens_reusados + 8, "reaproveitou o system E a pergunta 1 ({} reusados)", m2.tokens_reusados);
    assert!(m2.tokens_processados < m2.tokens_prompt - m1.tokens_reusados, "não reprocessou o começo da conversa");

    // 5) a mesma conversa do zero (pergunta avulsa) dá a mesma resposta: o reaproveitamento não muda nada
    let avulsa = ex::PedidoGerar {
        system: "Responda em português, numa frase curta.".into(),
        mensagens: vec![
            ex::Mensagem { papel: "user".into(), partes: vec![texto("Qual é a capital do Brasil?")] },
            ex::Mensagem { papel: "assistant".into(), partes: vec![texto(&f1.texto)] },
            ex::Mensagem { papel: "user".into(), partes: vec![texto("E da França?")] },
        ],
        parametros: guloso(24),
        ..Default::default()
    };
    let mut fluxo = c.gerar(avulsa).await.unwrap().into_inner();
    let mut fim_avulso = None;
    while let Some(ev) = fluxo.next().await {
        if let Some(ex::evento_geracao::Tipo::Fim(f)) = ev.unwrap().tipo {
            fim_avulso = Some(f);
        }
    }
    let fa = fim_avulso.expect("fim da avulsa");
    assert_eq!(fa.texto, f2.texto, "com reaproveitamento = sem reaproveitamento");
    assert_eq!(fa.metricas.unwrap().tokens_reusados, 0);

    // 6) texto de parada: para na primeira vírgula, que não entra na resposta
    let (_, f3, _) = canal
        .gerar(ex::Gerar {
            pedido_id: "g3".into(),
            sessao_id: "conversa".into(),
            partes: vec![texto("Liste cinco cores separadas por vírgula, sem mais nada.")],
            parametros: Some(ex::Parametros { parar_em: vec![",".into()], max_tokens: Some(48), ..Default::default() }),
            ..Default::default()
        })
        .await;
    println!("parada: {:?} ({})", f3.texto, f3.motivo);
    assert_eq!(f3.motivo, "parada");
    assert!(!f3.texto.contains(','));

    // 7) cancelar no meio
    canal.mandar(ex::do_cliente::Conteudo::Gerar(ex::Gerar {
        pedido_id: "longo".into(),
        sessao_id: "conversa".into(),
        partes: vec![texto("Escreva um texto longo sobre a história do Brasil.")],
        parametros: guloso(400),
        ..Default::default()
    }));
    loop {
        if let ex::do_motor::Conteudo::Delta(d) = canal.proxima().await
            && d.pedido_id == "longo"
        {
            break;
        }
    }
    let t = std::time::Instant::now();
    canal.mandar(ex::do_cliente::Conteudo::Cancelar(ex::Cancelar { pedido_id: "longo".into() }));
    let fim = loop {
        if let ex::do_motor::Conteudo::Fim(f) = canal.proxima().await
            && f.pedido_id == "longo"
        {
            break f;
        }
    };
    assert_eq!(fim.motivo, "cancelado");
    assert!(t.elapsed() < Duration::from_secs(5), "cancelou rápido ({:?})", t.elapsed());

    // 8) erros com código e frase
    canal.mandar(ex::do_cliente::Conteudo::Gerar(ex::Gerar { pedido_id: "e1".into(), sessao_id: "nao-existe".into(), partes: vec![texto("oi")], ..Default::default() }));
    let e = canal.esperar_erro().await;
    assert_eq!(e.codigo, ex::CodigoErro::SessaoInexistente as i32);
    canal.mandar(ex::do_cliente::Conteudo::Gerar(ex::Gerar {
        pedido_id: "e2".into(),
        sessao_id: "conversa".into(),
        partes: vec![ex::Parte { tipo: Some(ex::parte::Tipo::Audio(ex::Audio::default())) }],
        ..Default::default()
    }));
    let e = canal.esperar_erro().await;
    assert_eq!(e.codigo, ex::CodigoErro::SemSuporteAMidia as i32);
    canal.mandar(ex::do_cliente::Conteudo::Gerar(ex::Gerar {
        pedido_id: "e3".into(),
        sessao_id: "conversa".into(),
        partes: vec![ex::Parte { tipo: Some(ex::parte::Tipo::Imagem(ex::Imagem::default())) }],
        ..Default::default()
    }));
    let e = canal.esperar_erro().await;
    if enxerga {
        assert_eq!(e.codigo, ex::CodigoErro::MidiaInvalida as i32, "imagem vazia: {e:?}");
    } else {
        assert_eq!(e.codigo, ex::CodigoErro::SemSuporteAMidia as i32, "modelo sem visão: {e:?}");
    }
    let r = c.gerar(ex::PedidoGerar { modelo: "nao-existe".into(), mensagens: vec![ex::Mensagem { papel: "user".into(), partes: vec![texto("oi")] }], ..Default::default() }).await;
    assert_eq!(r.err().unwrap().code(), tonic::Code::NotFound);

    // 9) dois clientes ao mesmo tempo: a fila atende os dois, e o segundo sabe que esperou
    let mut c2 = cliente(&m).await;
    let mut canal2 = Canal::abrir(&mut c2, "segundo").await;
    let g_a = ex::Gerar { pedido_id: "a".into(), partes: vec![texto("Diga oi.")], parametros: guloso(12), ..Default::default() };
    let g_b = ex::Gerar { pedido_id: "b".into(), partes: vec![texto("Diga tchau.")], parametros: guloso(12), ..Default::default() };
    let (ra, rb) = tokio::join!(canal.gerar(g_a), async {
        tokio::time::sleep(Duration::from_millis(50)).await;
        canal2.gerar(g_b).await
    });
    assert!(!ra.1.texto.is_empty() && !rb.1.texto.is_empty());
    assert!(!rb.2.is_empty(), "o segundo recebeu a posição na fila");

    // 10) sessão reaberta pelo nome (hot reload de um script): o histórico e o KV continuam
    let mut canal3 = Canal::abrir(&mut c2, "recarregado").await;
    canal3.mandar(ex::do_cliente::Conteudo::AbrirSessao(ex::AbrirSessao { pedido_id: "a2".into(), sessao_id: "conversa".into(), reaproveitar: true, ..Default::default() }));
    match canal3.proxima().await {
        ex::do_motor::Conteudo::SessaoAberta(s) => {
            assert!(s.reaproveitada);
            assert!(s.tokens_no_contexto > aberta.tokens_no_contexto);
        }
        outro => panic!("esperava SessaoAberta, veio {outro:?}"),
    }

    // 11) o mesmo motor pelo named pipe
    #[cfg(windows)]
    {
        let caminho = nucleo::transporte::caminho_pipe(&m.pipe);
        let canal_pipe = Endpoint::from_static("http://motor-llm.pipe")
            .connect_with_connector(tower::service_fn(move |_| {
                let caminho = caminho.clone();
                async move {
                    let p = tokio::net::windows::named_pipe::ClientOptions::new().open(&caminho)?;
                    Ok::<_, std::io::Error>(TokioIo::new(p))
                }
            }))
            .await
            .unwrap();
        let s = MotorClient::new(canal_pipe).saude(ex::Vazio {}).await.unwrap().into_inner();
        assert_eq!(s.versao_protocolo, ex::VERSAO_PROTOCOLO);
        assert!(s.sessoes >= 1);
    }

    // 12) descarregar: o modelo volta para o disco
    let t = std::time::Instant::now();
    c.descarregar(ex::PedidoDescarregar { modelo: QWEN.into() }).await.unwrap();
    let situacao = loop {
        let q = m.nucleo.listar_modelos().into_iter().find(|x| x.nome == QWEN).unwrap();
        if q.situacao == ex::Situacao::NoDisco as i32 || t.elapsed() > Duration::from_secs(15) {
            break q.situacao;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    println!("descarregado em {:?}", t.elapsed());
    assert_eq!(situacao, ex::Situacao::NoDisco as i32);
}

/// O que falta nesta máquina para estes testes.
fn falta() -> Option<String> {
    pular::falta_modelo(&pasta_modelos().join(modelo_teste()))
}

/// Roda um teste assíncrono até o fim (o que o `#[tokio::test]` faria).
fn bloquear(f: impl Future<Output = ()>) {
    tokio::runtime::Builder::new_multi_thread().worker_threads(4).enable_all().build().unwrap().block_on(f)
}

fn main() -> std::process::ExitCode {
    pular::rodar(vec![
        pular::teste("contrato_ponta_a_ponta", falta, || bloquear(contrato_ponta_a_ponta())),
    ])
}
