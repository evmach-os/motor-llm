//! A versão 8 pelo contrato externo, sem modelo nenhum: baixar com o aceite da licença, reservar memória, os padrões novos e o
//! som. Nada é baixado: os pedidos param antes, na licença.

use nucleo::config::{Config, Dados, ReservaMemoria};
use protocolo::externo as ex;
use protocolo::externo::motor_client::MotorClient;
use std::sync::Arc;
use std::time::Duration;
use tokio_stream::StreamExt;
use tonic::Code;
use tonic::transport::{Channel, Endpoint};

async fn subir() -> (Arc<nucleo::Nucleo>, MotorClient<Channel>) {
    let dados = std::env::temp_dir().join(format!("motor-llm-v8-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dados);
    let dados = Dados::resolver(Some(dados)).unwrap();
    let mut cfg = Config { modelo_padrao: "modelo-local".into(), reserva_local: "modelo-local".into(), ..Config::default() };
    cfg.modelos.clear();
    cfg.memoria = ReservaMemoria { margem_vram_mb: 0, margem_ram_mb: 0, jogo_vram_mb: 0, jogo_ram_mb: 0, jogos: Vec::new() };
    dados.gravar_config(&cfg).unwrap();
    let nucleo = nucleo::Nucleo::iniciar(dados).unwrap();
    let acessos = nucleo::transporte::abrir(nucleo.clone(), "127.0.0.1:0", &format!("motor-llm-v8-{}", std::process::id())).await.unwrap();
    let tcp = format!("http://{}", acessos.tcp.unwrap());
    std::mem::forget(acessos);
    let c = MotorClient::new(Endpoint::from_shared(tcp).unwrap().connect().await.unwrap());
    (nucleo, c)
}

fn motivo(s: &tonic::Status) -> &str {
    s.metadata().get("motivo").map_or("", |v| v.to_str().unwrap())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_versao_8_pelo_contrato() {
    nucleo::preparar_processo();
    let (n, mut c) = subir().await;
    assert_eq!(c.saude(ex::Vazio {}).await.unwrap().into_inner().versao_protocolo, 8);

    // 1) a lista: todas as funções, com licença e uso comercial
    let l = c.baixaveis(ex::PedidoBaixaveis::default()).await.unwrap().into_inner();
    for f in ["texto", "transcricao", "voz", "3d", "imagem", "musica", "efeito"] {
        let da_funcao: Vec<_> = l.modelos.iter().filter(|m| m.funcao == f).collect();
        assert!(!da_funcao.is_empty() && da_funcao.iter().any(|m| m.recomendado), "{f}");
        assert!(
            da_funcao.iter().all(|m| m.estado == "ausente"
                && m.bytes > 0
                && !m.licenca.is_empty()
                && !m.licenca_url.is_empty()
                && m.uso_comercial != "desconhecido"),
            "{f}: {da_funcao:?}"
        );
    }
    let so = c.baixaveis(ex::PedidoBaixaveis { funcao: "musica".into() }).await.unwrap().into_inner();
    assert!(so.modelos.iter().all(|m| m.funcao == "musica" && m.uso_comercial == "livre"));
    assert_eq!(c.baixaveis(ex::PedidoBaixaveis { funcao: "nada".into() }).await.unwrap_err().code(), Code::InvalidArgument);

    // 2) sem o aceite da versão de agora, nem começa
    let pony = l.modelos.iter().find(|m| m.id == "pony-v6-xl").unwrap();
    assert!(!pony.versao_licenca.is_empty() && !pony.licenca_ja_aceita && pony.uso_comercial == "com_limite" && !pony.restricao.is_empty());
    for aceita in ["", "versao-velha"] {
        let q =
            ex::PedidoBaixar { funcao: "imagem".into(), id: "pony-v6-xl".into(), licenca_aceita: aceita.into(), origem: "teste".into() };
        let s = c.baixar(q).await.unwrap_err();
        assert_eq!((s.code(), motivo(&s)), (Code::FailedPrecondition, "licenca_nao_aceita"));
    }
    let nada = ex::PedidoBaixavel { funcao: "imagem".into(), id: "pony-v6-xl".into() };
    assert_eq!(c.cancelar_baixar(nada).await.unwrap_err().code(), Code::NotFound);
    let q = ex::PedidoBaixar { funcao: "imagem".into(), id: "nao-existe".into(), ..Default::default() };
    assert_eq!(c.baixar(q).await.unwrap_err().code(), Code::NotFound);

    // 3) a reserva vale enquanto o fluxo está aberto
    let pouco = ex::PedidoReserva { cliente: "evengia-runtime".into(), bytes_ram: 1 << 20, ..Default::default() };
    let mut f = c.reservar(pouco).await.unwrap().into_inner();
    let e = tokio::time::timeout(Duration::from_secs(10), f.next()).await.unwrap().unwrap().unwrap();
    assert!(e.atendida && e.esperando.is_empty() && e.ram_livre > 0, "{e:?}");
    let abertas = || nucleo::nivel::reservas().iter().filter(|r| r.cliente == "evengia-runtime").count();
    assert_eq!(abertas(), 1);
    drop(f);
    let ate = std::time::Instant::now() + Duration::from_secs(5);
    while abertas() > 0 {
        assert!(std::time::Instant::now() < ate, "a reserva ficou depois de o fluxo fechar");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let ruim = |q: ex::PedidoReserva| ex::PedidoReserva { cliente: "x".into(), ..q };
    assert_eq!(c.reservar(ruim(Default::default())).await.unwrap_err().code(), Code::InvalidArgument);
    let s = c.reservar(ruim(ex::PedidoReserva { bytes_ram: u64::MAX / 2, ..Default::default() })).await.unwrap_err();
    assert_eq!(motivo(&s), "sem_memoria");
    let s = c
        .reservar(ruim(ex::PedidoReserva { placa: "placa que não existe".into(), bytes_vram: 1, ..Default::default() }))
        .await
        .unwrap_err();
    assert_eq!(motivo(&s), "sem_placa");

    // 4) os padrões novos
    n.trocar_padrao("musica", nucleo::config::Padrao { modelo: "ace-step-1.5-turbo".into(), reserva: "ace-step-1.5-turbo-leve".into() })
        .unwrap();
    assert!(n.trocar_padrao("efeito", nucleo::config::Padrao { modelo: "ace-step-1.5-turbo".into(), reserva: String::new() }).is_err());
    let p = c.padroes(ex::Vazio {}).await.unwrap().into_inner().padroes;
    let m = p.iter().find(|p| p.funcao == "musica").unwrap();
    assert_eq!((m.modelo.as_str(), m.em_uso.as_str(), m.online), ("ace-step-1.5-turbo", "", false), "nada baixado: ninguém em uso");

    // 5) som e imagem sem modelo dizem o que falta
    assert!(c.modelos_som(ex::Vazio {}).await.unwrap().into_inner().modelos.iter().all(|m| !m.pronto && m.repetir));
    let s = c.gerar_som(ex::PedidoSom { tipo: "efeito".into(), prompt: "rain".into(), ..Default::default() }).await.unwrap_err();
    assert_eq!((s.code(), motivo(&s)), (Code::Unavailable, "modelo_ausente"));
    assert_eq!(c.gerar_som(ex::PedidoSom { tipo: "ruido".into(), ..Default::default() }).await.unwrap_err().code(), Code::InvalidArgument);
    assert!(c.tarefas_som(ex::PedidoTarefasSom::default()).await.unwrap().into_inner().tarefas.is_empty());
    assert_eq!(c.cancelar_som(ex::PedidoTarefasSom { id: "som-1".into() }).await.unwrap_err().code(), Code::NotFound);
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(8, 8).write_to(&mut png, image::ImageFormat::Png).unwrap();
    let s = c
        .gerar_imagem(ex::PedidoImagem { modo: "recorte".into(), imagens: vec![png.into_inner()], ..Default::default() })
        .await
        .unwrap_err();
    assert_eq!((s.code(), motivo(&s)), (Code::Unavailable, "modelo_ausente"), "o recorte existe no contrato; falta o BiRefNet");
}
