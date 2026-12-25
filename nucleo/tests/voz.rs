//! A voz e os padrões por função pelo contrato externo (`motorllm.v1`, versão 6): um cliente gRPC de verdade contra o
//! motor no próprio teste, com um motor de voz falso e um provedor falso em 127.0.0.1.

use nucleo::conjunto::Escolha;
use nucleo::config::{Config, Dados, Padrao, ReservaMemoria};
use nucleo::online::falso::{Resposta, Servidor};
use nucleo::voz::falso::MotorFalso;
use nucleo::voz::vozes::Rascunho;
use protocolo::externo as ex;
use protocolo::externo::motor_client::MotorClient;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;
use tokio_stream::StreamExt;
use tonic::Code;
use tonic::transport::{Channel, Endpoint};

async fn subir() -> (Arc<nucleo::Nucleo>, MotorClient<Channel>) {
    let dados = std::env::temp_dir().join(format!("motor-llm-voz-grpc-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dados);
    let dados = Dados::resolver(Some(dados)).unwrap();
    let mut cfg = Config { modelo_padrao: "modelo-local".into(), reserva_local: "modelo-local".into(), ..Config::default() };
    cfg.modelos.clear();
    // sem memória guardada para o jogo: o teste não depende de quanta há livre na máquina
    cfg.memoria = ReservaMemoria { margem_vram_mb: 0, margem_ram_mb: 0, jogo_vram_mb: 0, jogo_ram_mb: 0, jogos: Vec::new() };
    dados.gravar_config(&cfg).unwrap();
    let nucleo = nucleo::Nucleo::iniciar(dados).unwrap();
    let acessos = nucleo::transporte::abrir(nucleo.clone(), "127.0.0.1:0", &format!("motor-llm-voz-{}", std::process::id())).await.unwrap();
    let tcp = format!("http://{}", acessos.tcp.unwrap());
    std::mem::forget(acessos);
    let c = MotorClient::new(Endpoint::from_shared(tcp).unwrap().connect().await.unwrap());
    (nucleo, c)
}

fn par(modelo: &str, reserva: &str) -> Padrao {
    Padrao { modelo: modelo.into(), reserva: reserva.into() }
}

fn pedido(texto: &str) -> ex::PedidoFalar {
    ex::PedidoFalar { texto: texto.into(), ..Default::default() }
}

async fn falar(c: &mut MotorClient<Channel>, q: ex::PedidoFalar) -> Result<Vec<ex::PedacoVoz>, tonic::Status> {
    let mut f = c.falar(q).await?.into_inner();
    let mut l = Vec::new();
    while let Some(p) = f.next().await {
        l.push(p?);
    }
    Ok(l)
}

async fn padrao_de(c: &mut MotorClient<Channel>, funcao: &str) -> ex::PadraoFuncao {
    let l = c.padroes(ex::Vazio {}).await.unwrap().into_inner().padroes;
    assert_eq!(l.iter().map(|p| p.funcao.as_str()).collect::<Vec<_>>(), ["texto", "transcricao", "voz", "3d", "imagem", "musica", "efeito", "movimento", "video"]);
    l.into_iter().find(|p| p.funcao == funcao).unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn voz_e_padroes_pelo_contrato() {
    nucleo::preparar_processo();
    assert_eq!(ex::VERSAO_PROTOCOLO, 9);
    let (n, mut c) = subir().await;

    // 1) nada escolhido: diz por quê
    let e = c.voz(ex::Vazio {}).await.unwrap().into_inner();
    assert!(!e.disponivel && !e.motivo.is_empty() && e.vozes.is_empty() && e.modelos.iter().all(|m| !m.pronto));
    let st = falar(&mut c, pedido("oi")).await.unwrap_err();
    assert_eq!((st.code(), st.metadata().get("motivo").unwrap().to_str().unwrap()), (Code::Unavailable, "voz_indisponivel"));

    // 2) uma voz e um motor local (falso)
    let m = Arc::new(MotorFalso { pedacos: 200, pausa: Duration::from_millis(10), ..MotorFalso::novo("falso") });
    n.comp.voz.encaixar(m.clone());
    let voz = n
        .comp
        .voz
        .vozes
        .gravar(Rascunho {
            id: String::new(),
            nome: "Lucy".into(),
            idioma: "pt-BR".into(),
            modelo: "falso".into(),
            genero: Some(nucleo::voz::vozes::Genero::Feminino),
            faixa: None,
            online: [("elevenlabs".to_string(), "vozE".to_string())].into_iter().collect(),
        })
        .unwrap();
    let texto_antes = padrao_de(&mut c, "texto").await;
    n.trocar_padrao("voz", par("falso", "")).unwrap();
    // mudar a voz não mexe nos outros
    assert_eq!(padrao_de(&mut c, "texto").await, texto_antes);
    assert_eq!(padrao_de(&mut c, "transcricao").await.modelo, "whisper-small");
    let p = padrao_de(&mut c, "voz").await;
    assert_eq!((p.modelo.as_str(), p.em_uso.as_str(), p.online), ("falso", "falso", false));
    let e = c.voz(ex::Vazio {}).await.unwrap().into_inner();
    assert_eq!((e.vozes[0].genero.as_str(), e.vozes[0].faixa.as_str()), ("feminino", ""));
    assert!(e.disponivel && e.vozes[0].id == voz.id && e.vozes[0].padrao);
    // v8: sem gravação, nada foi declarado; com ela, a procedência sai pelo contrato
    assert_eq!((e.vozes[0].origem.as_str(), e.vozes[0].autorizada, e.vozes[0].sintetica), ("", false, None));
    let gravacao = nucleo::voz::vozes::NovaReferencia { emocao: "neutra".into(), transcricao: "Oi.".into(), origem: "Ana, estúdio próprio".into(), licenca: "CC BY 4.0".into(), autorizada: true, sintetica: Some(false) };
    let tom: Vec<u8> = (0..72_000).flat_map(|i| (((f64::from(i) * 0.05).sin() * 9000.0) as i16).to_le_bytes()).collect();
    n.comp.voz.vozes.guardar_referencia(&voz.id, &nucleo::voz::wav(24_000, &tom), &gravacao).unwrap();
    let v = c.voz(ex::Vazio {}).await.unwrap().into_inner().vozes.remove(0);
    assert_eq!((v.origem.as_str(), v.licenca.as_str(), v.autorizada, v.sintetica), ("Ana, estúdio próprio", "CC BY 4.0", true, Some(false)));

    // 3) o áudio chega enquanto é gerado; fechar o fluxo para o motor
    let mut f = c.falar(pedido("uma fala longa")).await.unwrap().into_inner();
    let p = f.next().await.unwrap().unwrap();
    assert_eq!((p.taxa_hz, p.modelo.as_str(), p.fim), (16_000, "falso", false));
    assert!(m.entregues.load(Ordering::Relaxed) < 100, "o primeiro pedaço só chegou no fim");
    drop(f);
    tokio::time::sleep(Duration::from_millis(300)).await;
    let parou = m.entregues.load(Ordering::Relaxed);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(parou < 200 && m.entregues.load(Ordering::Relaxed) == parou, "a geração seguiu sem ninguém ouvindo");

    // 4) online: sem o aceite, FAILED_PRECONDITION, e não vira padrão
    let srv = Servidor::subir(vec![Resposta::bruta("audio/pcm", vec![1; 48_000])]);
    let online = "elevenlabs:eleven_v4";
    let q = ex::PedidoFalar { modelo: online.into(), ..pedido("oi") };
    let st = falar(&mut c, q.clone()).await.unwrap_err();
    assert_eq!((st.code(), st.metadata().get("motivo").unwrap().to_str().unwrap()), (Code::FailedPrecondition, "consentimento_online"));
    assert!(n.trocar_padrao("voz", par(online, "falso")).is_err());
    n.aceitar_online(nucleo::online::VERSAO_TEXTO, "teste").unwrap();
    n.comp.online.gravar_chave("elevenlabs", "sk_FALSA0123456789abcdef").unwrap();
    n.comp.online.gravar_url("elevenlabs", &srv.url).unwrap();
    n.trocar_padrao("voz", par(online, "falso")).unwrap();
    assert!(padrao_de(&mut c, "voz").await.online);
    let l = falar(&mut c, pedido("oi")).await.unwrap();
    assert_eq!((l[0].modelo.as_str(), l[0].do_cache, l.last().unwrap().duracao_ms), (online, false, 1000));
    assert!(falar(&mut c, q).await.unwrap()[0].do_cache);
    assert_eq!(srv.recebidos().len(), 1);
    // a chamada aparece na depuração como voz
    let ch = c.chamadas_online(ex::PedidoChamadasOnline::default()).await.unwrap().into_inner().chamadas;
    assert!(ch.iter().any(|x| x.tipo == "voz"));

    // 5) revogar: a reserva local assume
    n.revogar_online("teste").unwrap();
    assert_eq!(padrao_de(&mut c, "voz").await.em_uso, "falso");

    // 6) um nível no lugar do modelo: o que atende, ou vazio (e aí a reserva)
    n.trocar_padrao("voz", par("@automatico", "")).unwrap();
    let p = padrao_de(&mut c, "voz").await;
    assert_eq!((p.modelo.as_str(), p.em_uso.as_str(), p.online), ("@automatico", "falso", false));
    n.trocar_padrao("voz", par("@alto", "")).unwrap();
    assert_eq!(padrao_de(&mut c, "voz").await.em_uso, "");
    let st = falar(&mut c, pedido("oi")).await.unwrap_err();
    assert!(st.code() == Code::Unavailable && st.message().contains("alto"), "{st:?}");
    n.trocar_padrao("transcricao", par("@baixo", "")).unwrap();
    assert_eq!(padrao_de(&mut c, "transcricao").await.em_uso, ""); // nada baixado aqui
    let f = c.fala(ex::Vazio {}).await.unwrap().into_inner();
    assert!(f.modelos.iter().all(|m| m.uso.as_ref().is_some_and(|u| u.nivel == "baixo" && u.bytes_vram == 0 && u.bytes_ram > 0)));
    // no texto, sem modelo no nível, vale a reserva; e o cliente antigo nunca vê o nome do nível
    n.trocar_padrao("texto", par("@medio", "modelo-local")).unwrap();
    assert_eq!(padrao_de(&mut c, "texto").await.em_uso, "modelo-local");
    assert_eq!(c.modelos(ex::Vazio {}).await.unwrap().into_inner().padrao, "modelo-local");
    for (funcao, ruim) in [("texto", "@enorme"), ("voz", "@enorme"), ("transcricao", "@x"), ("3d", "@alto")] {
        assert!(n.trocar_padrao(funcao, par(ruim, "")).is_err(), "{funcao} {ruim}");
    }

    n.aceitar_online(nucleo::online::VERSAO_TEXTO, "teste").unwrap();
    // texto online com voz local: cada padrão é de um lado, e a conta de memória não soma o texto
    n.trocar_padrao("voz", par("falso", "")).unwrap();
    n.trocar_padrao("texto", par("google:gemini-3.8-flash", "")).unwrap();
    let (t, v) = (padrao_de(&mut c, "texto").await, padrao_de(&mut c, "voz").await);
    assert_eq!((t.modelo.as_str(), t.online, v.modelo.as_str(), v.em_uso.as_str(), v.online), ("google:gemini-3.8-flash", true, "falso", "falso", false));
    let l = falar(&mut c, pedido("a voz daqui diz o texto de lá")).await.unwrap();
    assert!(l.first().unwrap().modelo == "falso" && l.last().unwrap().fim);
    // vazio mantém o online escolhido; `local` volta ao do conjunto
    let (com, sem) = (n.conjuntos(&Escolha { voz: "local".into(), ..Default::default() }).unwrap(), n.conjuntos(&Escolha { texto: "local".into(), voz: "local".into() }).unwrap());
    for (com, sem) in com.iter().zip(&sem) {
        assert_eq!((com.partes[0].online, com.partes[0].vram, com.partes[0].ram, com.partes[0].falta), (true, 0, 0, false), "{com:?}");
        assert_eq!((com.vram, com.ram), (com.partes[1].vram + com.partes[2].vram, com.partes[1].ram + com.partes[2].ram));
        // sem placa de vídeo, o texto fica na RAM
        assert!(!sem.partes[0].online && sem.vram + sem.ram > com.vram + com.ram);
        assert!(!com.partes[2].modelo.is_empty() && !com.partes[2].online && com.partes[2].vram > 0);
    }
    // aplicar não exige baixar o texto local nem mexe no online
    n.aplicar_conjunto("minimo", &Escolha { voz: "local".into(), ..Default::default() }).unwrap();
    let cfg = n.config();
    assert_eq!((cfg.modelo_padrao.as_str(), cfg.padroes.voz.modelo.as_str()), ("google:gemini-3.8-flash", "@baixo"));
    assert!(n.conjuntos(&Escolha::default()).unwrap()[0].ativo);
    assert!(n.aplicar_conjunto("minimo", &Escolha { texto: "local".into(), ..Default::default() }).unwrap_err().contains("baixe antes"));
}
