//! Os modelos online pelo contrato externo (`motorllm.v1`), de ponta a ponta: um cliente gRPC de verdade contra o
//! motor rodando no próprio teste, e um provedor FALSO em 127.0.0.1 no lugar da API externa. Nenhuma chamada sai
//! da máquina, e nenhum modelo local é preciso.
//!
//! Teste opcional ao vivo (gasta crédito de verdade!): `MOTORLLM_TESTE_<PROVEDOR>=<chave>` (ex.:
//! `MOTORLLM_TESTE_ANTHROPIC`) roda uma pergunta curta no 1º recomendado de cada provedor com chave, com
//! `-- --ignored`. Sem isso, aparece como ignored.

use nucleo::config::{Config, Dados};
use nucleo::online::falso::{Resposta, Servidor};
use protocolo::externo as ex;
use protocolo::externo::motor_client::MotorClient;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_stream::StreamExt;
use tokio_stream::wrappers::UnboundedReceiverStream;
use tonic::transport::{Channel, Endpoint};

const CHAVE: &str = "sk-proj-FALSA-integracao-0123456789abcdef";

async fn subir(nome: &str) -> (Arc<nucleo::Nucleo>, MotorClient<Channel>) {
    let dados = std::env::temp_dir().join(format!("motor-llm-online-grpc-{nome}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dados);
    let dados = Dados::resolver(Some(dados)).unwrap();
    // nenhum modelo local: a reserva é um nome qualquer (não precisa existir para estes testes)
    let mut cfg = Config { modelo_padrao: "modelo-local".into(), reserva_local: "modelo-local".into(), ..Config::default() };
    cfg.modelos.clear();
    dados.gravar_config(&cfg).unwrap();
    let nucleo = nucleo::Nucleo::iniciar(dados).unwrap();
    let pipe = format!("motor-llm-online-{nome}-{}", std::process::id());
    let acessos = nucleo::transporte::abrir(nucleo.clone(), "127.0.0.1:0", &pipe).await.unwrap();
    let tcp = format!("http://{}", acessos.tcp.unwrap());
    std::mem::forget(acessos);
    let c = MotorClient::new(Endpoint::from_shared(tcp).unwrap().connect().await.unwrap());
    (nucleo, c)
}

fn texto(t: &str) -> ex::Parte {
    ex::Parte { tipo: Some(ex::parte::Tipo::Texto(t.into())) }
}

fn pergunta(modelo: &str, t: &str) -> ex::PedidoGerar {
    ex::PedidoGerar {
        modelo: modelo.into(),
        mensagens: vec![ex::Mensagem { papel: "user".into(), partes: vec![texto(t)] }],
        ..Default::default()
    }
}

fn resposta_ok(t: &str) -> Resposta {
    Resposta::sse(&[
        ("", &format!(r#"{{"choices":[{{"index":0,"delta":{{"content":{}}}}}]}}"#, serde_json::json!(t))),
        ("", r#"{"choices":[{"index":0,"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":30,"completion_tokens":4}}"#),
        ("", "[DONE]"),
    ])
}

/// Junta um Gerar avulso: (texto, fim) ou o erro.
async fn gerar(c: &mut MotorClient<Channel>, p: ex::PedidoGerar) -> Result<(String, ex::Fim), tonic::Status> {
    let mut fluxo = c.gerar(p).await?.into_inner();
    let mut t = String::new();
    while let Some(e) = fluxo.next().await {
        match e?.tipo {
            Some(ex::evento_geracao::Tipo::Delta(d)) if !d.pensamento => t.push_str(&d.texto),
            Some(ex::evento_geracao::Tipo::Fim(f)) => return Ok((t, f)),
            Some(ex::evento_geracao::Tipo::Erro(e)) => return Err(tonic::Status::aborted(format!("{}|{}", e.motivo, e.mensagem))),
            _ => {}
        }
    }
    Err(tonic::Status::internal("o fluxo acabou sem Fim"))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn online_pelo_contrato() {
    nucleo::preparar_processo();
    let srv = Servidor::subir(vec![resposta_ok("Olá do provedor.")]);
    let (n, mut c) = subir("contrato").await;
    let modelo = "openai:gpt-6-luna";

    // 1) sem consentimento: o estado diz, a lista não mostra online, e o pedido falha com FAILED_PRECONDITION
    let e = c.online(ex::Vazio {}).await.unwrap().into_inner();
    let cons = e.consentimento.clone().unwrap();
    assert!(!cons.aceito && cons.versao_texto >= 1 && !cons.texto.is_empty());
    assert_eq!(e.provedores.len(), 9);
    assert!(e.provedores.iter().all(|p| !p.chave_configurada));
    let st = gerar(&mut c, pergunta(modelo, "oi")).await.unwrap_err();
    assert_eq!(st.code(), tonic::Code::FailedPrecondition, "{st:?}");
    assert_eq!(st.metadata().get("motivo").unwrap(), "consentimento_online");
    assert!(srv.recebidos().is_empty(), "nada pode sair antes do aceite");
    // nem pelo canal
    let (tx, rx) = mpsc::unbounded_channel();
    let mut canal = c.canal(UnboundedReceiverStream::new(rx)).await.unwrap().into_inner();
    let manda = |x: ex::do_cliente::Conteudo| tx.send(ex::DoCliente { conteudo: Some(x) }).unwrap();
    manda(ex::do_cliente::Conteudo::Ola(ex::Ola { cliente: "teste".into(), versao_protocolo: 4 }));
    manda(ex::do_cliente::Conteudo::AbrirSessao(ex::AbrirSessao {
        pedido_id: "a1".into(),
        sessao_id: "s-online".into(),
        modelo: modelo.into(),
        ..Default::default()
    }));
    let erro = loop {
        match canal.next().await.unwrap().unwrap().conteudo.unwrap() {
            ex::do_motor::Conteudo::BemVindo(b) => assert!(!b.online_aceito),
            ex::do_motor::Conteudo::Erro(e) => break e,
            _ => {}
        }
    };
    assert_eq!((erro.codigo, erro.motivo.as_str()), (ex::CodigoErro::ConsentimentoOnline as i32, "consentimento_online"));
    let lista = c.modelos(ex::Vazio {}).await.unwrap().into_inner();
    assert!(lista.modelos.iter().all(|m| !m.online));
    // nem virar padrão
    let cfg = Config { modelo_padrao: modelo.into(), ..n.config() };
    assert!(n.alterar_config(cfg.clone()).is_err());

    // 2) o aceite: versão errada não vale; a certa vale (e fica gravada)
    let st =
        c.decidir_consentimento(ex::PedidoConsentimento { aceitar: true, versao_texto: 999, origem: "teste".into() }).await.unwrap_err();
    assert_eq!(st.code(), tonic::Code::FailedPrecondition);
    let e = c
        .decidir_consentimento(ex::PedidoConsentimento { aceitar: true, versao_texto: cons.versao_texto, origem: "studio".into() })
        .await
        .unwrap()
        .into_inner();
    let cons = e.consentimento.unwrap();
    assert!(cons.aceito && cons.aceito_por == "grpc:studio" && cons.aceito_em_unix_ms > 0);

    // 3) sem chave: erro claro (motivo sem_chave), ainda sem sair nada
    let st = gerar(&mut c, pergunta(modelo, "oi")).await.unwrap_err();
    assert!(st.message().starts_with("sem_chave|"), "{st:?}");
    n.comp.online.gravar_chave("openai", CHAVE).unwrap();
    n.comp.online.gravar_url("openai", &srv.url).unwrap();
    n.comp.online.adicionar_modelo(modelo).unwrap();

    // 4) agora funciona: streaming, métricas com provedor, e o modelo aparece na lista como online
    let (t, fim) = gerar(&mut c, pergunta(modelo, "oi")).await.unwrap();
    assert_eq!(t, "Olá do provedor.");
    let m = fim.metricas.unwrap();
    assert_eq!((m.provedor.as_str(), m.dispositivo.as_str(), m.tokens_prompt, m.tokens_gerados), ("openai", "online", 30, 4));
    assert!(m.custo_usd >= 0.0); // a OpenAI não informa o custo no fluxo; sem preço na tabela, fica 0 (desconhecido)
    let lista = c.modelos(ex::Vazio {}).await.unwrap().into_inner();
    let om = lista.modelos.iter().find(|m| m.nome == modelo).expect("o online na lista");
    assert!(om.online && om.provedor == "openai" && om.dispositivo == "online");
    assert_eq!(om.situacao, ex::Situacao::Online as i32);
    let e = c.online(ex::Vazio {}).await.unwrap().into_inner();
    assert!(e.provedores.iter().any(|p| p.id == "openai" && p.chave_configurada));

    // 5) uma sessão: o 2º turno leva o histórico
    srv.trocar(vec![resposta_ok("Primeira.")]);
    manda(ex::do_cliente::Conteudo::AbrirSessao(ex::AbrirSessao {
        pedido_id: "a2".into(),
        sessao_id: "s-online".into(),
        modelo: modelo.into(),
        system: "Seja breve.".into(),
        ..Default::default()
    }));
    manda(ex::do_cliente::Conteudo::Gerar(ex::Gerar {
        pedido_id: "g1".into(),
        sessao_id: "s-online".into(),
        partes: vec![texto("um")],
        ..Default::default()
    }));
    let mut fins = 0;
    while fins < 1 {
        if let ex::do_motor::Conteudo::Fim(f) = canal.next().await.unwrap().unwrap().conteudo.unwrap() {
            assert_eq!(f.texto, "Primeira.");
            fins += 1;
        }
    }
    srv.trocar(vec![resposta_ok("Segunda.")]);
    manda(ex::do_cliente::Conteudo::Gerar(ex::Gerar {
        pedido_id: "g2".into(),
        sessao_id: "s-online".into(),
        partes: vec![texto("dois")],
        ..Default::default()
    }));
    loop {
        if let ex::do_motor::Conteudo::Fim(f) = canal.next().await.unwrap().unwrap().conteudo.unwrap() {
            assert_eq!(f.texto, "Segunda.");
            break;
        }
    }
    let ultimo = srv.recebidos().last().unwrap().json();
    let msgs = ultimo["messages"].as_array().unwrap();
    assert_eq!(msgs.iter().map(|m| m["role"].as_str().unwrap()).collect::<Vec<_>>(), ["system", "user", "assistant", "user"]);
    assert_eq!(msgs[2]["content"], "Primeira.");

    // 6) vira padrão; BemVindo e Modelos mostram
    n.alterar_config(cfg).unwrap();
    assert_eq!(c.modelos(ex::Vazio {}).await.unwrap().into_inner().padrao, modelo);
    srv.trocar(vec![resposta_ok("Pelo padrão.")]);
    let (t, _) = gerar(&mut c, pergunta("", "oi")).await.unwrap();
    assert_eq!(t, "Pelo padrão.");

    // 6b) 3D pelo contrato: estimar, gerar com andamento, listar e baixar em pedaços
    n.comp.tresd.com_intervalo(Duration::from_millis(10));
    let e = c.modelos3d(ex::Vazio {}).await.unwrap().into_inner();
    assert!(e.consentimento_aceito && e.provedores.len() == 4 && e.provedores.iter().all(|p| !p.pronto));
    let mut p3 = ex::Pedido3d { provedor: "tripo".into(), prompt: "um baú".into(), textura: true, ..Default::default() };
    p3.set_tipo(ex::Tipo3d::Texto);
    assert_eq!(c.estimar3d(p3.clone()).await.unwrap().into_inner().usd, Some(0.40));
    assert_eq!(c.gerar3d(p3.clone()).await.err().unwrap().metadata().get("motivo").unwrap(), "sem_chave");
    n.comp.online.gravar_chave("tripo", CHAVE).unwrap();
    n.comp.online.gravar_url("tripo", &srv.url).unwrap();
    let modelo_3d = nucleo::tresd::glb::exemplo();
    srv.trocar(vec![
        Resposta::json(200, r#"{"code":0,"data":{"task_id":"t1"}}"#),
        Resposta::json(200, &format!(r#"{{"code":0,"data":{{"status":"success","output":{{"model_url":"{}/m.glb"}}}}}}"#, srv.url)),
        Resposta::bruta("model/gltf-binary", modelo_3d.clone()),
    ]);
    let r = c.aperfeicoar3d(ex::PedidoTarefas3d { id: "nada".into() }).await.err().unwrap();
    assert_eq!(r.code(), tonic::Code::InvalidArgument, "{r:?}");
    let mut fluxo = c.gerar3d(p3.clone()).await.unwrap().into_inner();
    let mut ultima = ex::Tarefa3d::default();
    while let Some(t) = fluxo.next().await {
        ultima = t.unwrap();
    }
    assert_eq!((ultima.estado.as_str(), ultima.erro.as_str(), ultima.triangulos), ("pronta", "", 1));
    let mut fluxo = c.arquivo3d(ex::PedidoArquivo3d { id: ultima.id.clone(), nome: "modelo.glb".into() }).await.unwrap().into_inner();
    let mut bytes = Vec::new();
    while let Some(p) = fluxo.next().await {
        bytes.extend(p.unwrap().dados);
    }
    assert_eq!(bytes, modelo_3d);
    assert_eq!(c.tarefas3d(ex::PedidoTarefas3d::default()).await.unwrap().into_inner().tarefas.len(), 1);

    // 7) a chave nunca sai: nem no estado, nem nos modelos, nem no registro
    let e = c.online(ex::Vazio {}).await.unwrap().into_inner();
    let lista = c.modelos(ex::Vazio {}).await.unwrap().into_inner();
    let tudo = format!("{e:?}{lista:?}{}", serde_json::to_string(&n.comp.registro.historico(0).0).unwrap());
    assert!(!tudo.contains(CHAVE) && !tudo.contains("FALSA-integracao"));

    // 8) revogar: para na hora, a sessão online deixa de atender, o padrão volta para a reserva local
    let antes = srv.recebidos().len();
    let e = c
        .decidir_consentimento(ex::PedidoConsentimento { aceitar: false, versao_texto: 0, origem: "studio".into() })
        .await
        .unwrap()
        .into_inner();
    assert!(!e.consentimento.unwrap().aceito);
    assert_eq!(c.modelos(ex::Vazio {}).await.unwrap().into_inner().padrao, "modelo-local");
    assert!(c.modelos(ex::Vazio {}).await.unwrap().into_inner().modelos.iter().all(|m| !m.online));
    let st = gerar(&mut c, pergunta(modelo, "oi")).await.unwrap_err();
    assert_eq!(st.code(), tonic::Code::FailedPrecondition);
    let st = c.gerar3d(p3).await.err().unwrap();
    assert_eq!((st.code(), st.metadata().get("motivo").unwrap().to_str().unwrap()), (tonic::Code::FailedPrecondition, "consentimento_online"));
    manda(ex::do_cliente::Conteudo::Gerar(ex::Gerar {
        pedido_id: "g3".into(),
        sessao_id: "s-online".into(),
        partes: vec![texto("três")],
        ..Default::default()
    }));
    loop {
        if let ex::do_motor::Conteudo::Erro(e) = canal.next().await.unwrap().unwrap().conteudo.unwrap() {
            assert_eq!(e.motivo, "consentimento_online");
            break;
        }
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(srv.recebidos().len(), antes, "depois de revogar, nada sai");

    // 9) v4: o histórico de desempenho e as chamadas, pelo contrato — com as recusas por falta de aceite
    let l = c.desempenho(ex::PedidoDesempenho::default()).await.unwrap().into_inner();
    let boa = l.medidas.iter().find(|m| m.resultado == "ok" && m.pedido_id == "g2").expect("a medida do g2");
    let o = boa.metricas.as_ref().unwrap().online.as_ref().unwrap();
    assert_eq!((o.tokens_entrada, o.tokens_saida, o.tokens_raciocinio, o.chamadas), (Some(30), Some(4), None, 1));
    assert_eq!(l.medidas.iter().filter(|m| m.resultado == "sem_aceite").count(), 5, "{:?}", l.medidas);
    let ch = c.chamadas_online(ex::PedidoChamadasOnline { pedido_id: "g2".into(), ..Default::default() }).await.unwrap().into_inner();
    assert_eq!(ch.chamadas.len(), 1);
    let ch = &ch.chamadas[0];
    assert!(!ch.linha_do_tempo.is_empty() && ch.tentativas[0].status_http == Some(200));
    assert!(ch.cabecalhos_pedido.iter().any(|h| h.nome == "authorization" && h.valor == "***"));
    // nem a chave nem o conteúdo passam pelo gRPC, e o conteúdo online não vai para o JSONL do registro
    assert!(!format!("{ch:?}{l:?}").contains("Segunda.") && !format!("{ch:?}{l:?}").contains(CHAVE));
    let raiz = &n.comp.dados.raiz;
    let mut disco = String::new();
    for d in ["registros", "desempenho", "online/chamadas"] {
        for a in std::fs::read_dir(raiz.join(d)).unwrap().flatten() {
            let t = std::fs::read_to_string(a.path()).unwrap();
            assert!(!t.contains(CHAVE), "{}", a.path().display());
            if d != "online/chamadas" {
                disco.push_str(&t);
            }
        }
    }
    assert!(disco.contains("\"g2\"") && !disco.contains("Segunda.") && !disco.contains("Seja breve."));
}

/// Ao vivo, só com `MOTORLLM_TESTE_<PROVEDOR>` e `--ignored` (gasta crédito de verdade).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "chama provedores de verdade e GASTA CRÉDITO: defina MOTORLLM_TESTE_<PROVEDOR> e rode com --ignored"]
async fn online_ao_vivo_opcional() {
    let com_chave: Vec<_> = nucleo::online::provedores::PROVEDORES
        .iter()
        .filter_map(|p| std::env::var(p.var_teste).ok().filter(|k| !k.trim().is_empty()).map(|k| (p, k)))
        .collect();
    assert!(!com_chave.is_empty(), "defina MOTORLLM_TESTE_<PROVEDOR>=<chave> (ex.: MOTORLLM_TESTE_ANTHROPIC)");
    nucleo::preparar_processo();
    let (n, mut c) = subir("ao-vivo").await;
    n.aceitar_online(nucleo::online::VERSAO_TEXTO, "teste ao vivo").unwrap();
    for (p, chave) in com_chave {
        n.comp.online.gravar_chave(p.id, chave.trim()).unwrap();
        let modelo = std::env::var(format!("{}_MODELO", p.var_teste)).unwrap_or_else(|_| format!("{}:{}", p.id, p.recomendados[0].modelo));
        let mut pedido = pergunta(&modelo, "Responda só com a palavra: pronto");
        pedido.parametros = Some(ex::Parametros { max_tokens: Some(16), ..Default::default() });
        match gerar(&mut c, pedido).await {
            Ok((t, f)) => eprintln!("{modelo}: {t:?} ({:?})", f.metricas.map(|m| (m.tokens_prompt, m.tokens_gerados, m.custo_usd))),
            Err(e) => panic!("{modelo}: {e:?}"),
        }
    }
}
