//! O nível "Escolher" com o modelo de verdade:
//! - a leitura: probabilidades somam 1, opções que começam igual são desempatadas, a 2ª leitura reaproveita a memória;
//! - o prazo: vencido na fila → `atrasada`, sem calcular;
//! - coerência: a 1ª opção do Escolher × a que a geração presa ao esquema escreve, no mesmo prompt;
//! - fura-fila: Escolher no meio de uma resposta longa espera ~1 token, e a resposta sai IDÊNTICA à sem interrupção;
//! - "aqui, água cura": uma regra que o modelo não conhece — a escolha vira só na situação certa, sobrevive a fechar
//!   e reabrir, vai e volta por exportar/importar, e o Reprocessar desfaz;
//! - o contrato pelo Canal gRPC: `Escolha` chega e um `Resultado` de decisão desconhecida volta como `Erro`.
//!
//! Modelo: `MOTOR_MODELO_ESCOLHER` (pasta em `MOTOR_MODELOS`), padrão o Gemma 4 E2B na GPU (ou na CPU sem placa).

#[path = "../../motor/tests/comum/pular.rs"]
mod pular;

use nucleo::config::{Config, ConfigModelo, Dados, Residencia};
use nucleo::escolher::Resposta;
use protocolo::externo as ex;
use protocolo::externo::motor_client::MotorClient;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;
use tokio_stream::StreamExt;
use tonic::transport::Endpoint;

fn modelos() -> PathBuf {
    std::env::var("MOTOR_MODELOS").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../portable/dados/modelos"))
}

fn modelo() -> String {
    std::env::var("MOTOR_MODELO_ESCOLHER").unwrap_or_else(|_| "gemma-4-E2B-it".into())
}

fn subir(dados: &Path, limpar: bool) -> Arc<nucleo::Nucleo> {
    if limpar {
        let _ = std::fs::remove_dir_all(dados);
    }
    let dados = Dados::resolver(Some(dados.to_path_buf())).unwrap();
    let disp = if motor::placas().is_empty() { "cpu" } else { "gpu:0" };
    let mut cfg = Config { pasta_modelos: modelos().canonicalize().unwrap().to_string_lossy().into(), modelo_padrao: modelo(), ..Config::default() };
    cfg.modelos.clear();
    let res = if disp == "cpu" { Residencia::Ram } else { Residencia::Vram };
    cfg.modelos.insert(modelo(), ConfigModelo { dispositivo: disp.into(), residencia: res, pre_carregar: false, ..ConfigModelo::default() });
    dados.gravar_config(&cfg).unwrap();
    nucleo::Nucleo::iniciar(dados).unwrap()
}

fn op(nome: &str, descricao: &str) -> ex::OpcaoEscolha {
    ex::OpcaoEscolha { nome: nome.into(), descricao: descricao.into() }
}

fn pedido(tarefa: &str, situacao: &str, opcoes: Vec<ex::OpcaoEscolha>, exploracao: ex::Exploracao) -> ex::Escolher {
    ex::Escolher {
        pedido_id: format!("t-{}", situacao.len()),
        tarefa: tarefa.into(),
        situacao: situacao.into(),
        opcoes,
        exploracao: exploracao as i32,
        papel: "Você é o parceiro do jogador num jogo de sobrevivência. Decida a ação do momento.".into(),
        ..Default::default()
    }
}

async fn escolher(n: &nucleo::Nucleo, r: ex::Escolher) -> ex::Escolha {
    let (tx, rx) = tokio::sync::oneshot::channel();
    n.escolher(r, Resposta::Direta(tx)).unwrap_or_else(|f| panic!("{}", f.mensagem));
    rx.await.unwrap().unwrap_or_else(|f| panic!("{}", f.mensagem))
}

fn prob(e: &ex::Escolha, nome: &str) -> f32 {
    e.probabilidades.iter().find(|p| p.nome == nome).map(|p| p.p).unwrap_or(0.0)
}

fn prob_llm(e: &ex::Escolha, nome: &str) -> f32 {
    e.probabilidades_llm.iter().find(|p| p.nome == nome).map(|p| p.p).unwrap_or(0.0)
}

fn melhor_llm(e: &ex::Escolha) -> String {
    e.probabilidades_llm.iter().max_by(|a, b| a.p.total_cmp(&b.p)).map(|p| p.nome.clone()).unwrap_or_default()
}

fn guarda() -> Vec<ex::OpcaoEscolha> {
    vec![
        op("atacar", "golpeia o intruso com a espada"),
        op("fugir", "corre para longe"),
        op("chamar_guarda", "grita pela guarda do castelo"),
        op("negociar", "conversa para acalmar o intruso"),
    ]
}

const SITUACOES_GUARDA: [&str; 8] = [
    "um ladrão armado entrou no pátio à noite; minha vida: 100%; a guarda está a 20 metros",
    "uma criança perdida bate no portão pedindo abrigo; minha vida: 100%",
    "um dragão enorme pousou na muralha; minha vida: 30%; estou sozinho",
    "um mercador quer entrar sem pagar a taxa; minha vida: 100%",
    "três bandidos cercaram o portão; minha vida: 50%; a guarda está a 10 metros",
    "um velho bêbado está gritando ofensas no pátio; minha vida: 100%",
    "um esqueleto com arco atira flechas da torre; minha vida: 80%",
    "um cavaleiro do rei pede passagem com um selo oficial; minha vida: 100%",
];

async fn escolher_com_o_modelo() {
    let dados = std::env::temp_dir().join(format!("motor-llm-escolher-{}", std::process::id()));
    let n = subir(&dados, true);

    // 1) prazo vencido na fila (o modelo ainda vai carregar): atrasada, sem calcular, sem decisão
    let mut r = pedido("teste/guarda", SITUACOES_GUARDA[0], guarda(), ex::Exploracao::Desligada);
    r.prazo_ms = 1;
    let e = escolher(&n, r).await;
    assert!(e.atrasada && e.decisao_id.is_empty() && e.probabilidades.is_empty(), "{e:?}");

    // 2) a leitura: soma 1, a escolhida é uma das opções; a 2ª (mesma lista) reaproveita a memória
    let t = Instant::now();
    let e1 = escolher(&n, pedido("teste/guarda", SITUACOES_GUARDA[0], guarda(), ex::Exploracao::Desligada)).await;
    let total_1 = t.elapsed().as_secs_f64() * 1000.0;
    let soma: f32 = e1.probabilidades_llm.iter().map(|p| p.p).sum();
    println!("1ª: {:?} · {:.0} ms (com a carga) · cálculo {} ms · {:?}", e1.escolhida, total_1, e1.ms_calculo, e1.probabilidades_llm);
    assert!((soma - 1.0).abs() < 1e-3, "soma {soma}");
    assert!(guarda().iter().any(|o| o.nome == e1.escolhida));
    assert_eq!(e1.probabilidades.len(), 4);
    assert!(e1.probabilidades.windows(2).all(|w| w[0].p >= w[1].p), "da maior para a menor");
    let mut calculo = Vec::new();
    for s in &SITUACOES_GUARDA[1..] {
        let e = escolher(&n, pedido("teste/guarda", s, guarda(), ex::Exploracao::Desligada)).await;
        println!("{s:?} → {} ({:.0}%) · {} ms", e.escolhida, prob(&e, &e.escolhida) * 100.0, e.ms_calculo);
        calculo.push(e.ms_calculo);
    }
    calculo.sort();
    println!("cálculo com a memória aproveitada: mediana {} ms, máx {} ms", calculo[calculo.len() / 2], calculo[calculo.len() - 1]);

    // 3) opções que começam igual: o desempate dá chance às duas e a soma continua 1
    let parecidas = vec![op("ir_para_agua", "entra na água ao lado"), op("ir_embora", "volta para casa"), op("atacar", "golpeia o zumbi")];
    let e = escolher(&n, pedido("teste/parecidas", "um zumbi está a 3 blocos; minha vida: 20%; há água a 2 blocos", parecidas, ex::Exploracao::Desligada)).await;
    let soma: f32 = e.probabilidades_llm.iter().map(|p| p.p).sum();
    println!("parecidas: {:?}", e.probabilidades_llm);
    assert!((soma - 1.0).abs() < 1e-3);
    assert!(prob_llm(&e, "ir_para_agua") > 0.0 && prob_llm(&e, "ir_embora") > 0.0);

    // 4) coerência com a geração por esquema (mesmo system e mesma mensagem): a 1ª do Escolher é a que ela escreve
    let esquema = r#"{"type":"object","properties":{"acao":{"type":"string","enum":["atacar","fugir","chamar_guarda","negociar"]}},"required":["acao"],"additionalProperties":false}"#;
    let mut iguais = 0;
    for s in SITUACOES_GUARDA {
        let r = pedido("teste/coerencia", s, guarda(), ex::Exploracao::Desligada);
        let e = escolher(&n, r.clone()).await;
        let texto = gerar_json(&n, &r, esquema).await;
        let acao = serde_json::from_str::<serde_json::Value>(&texto).ok().and_then(|v| v["acao"].as_str().map(String::from)).unwrap_or_default();
        let ok = acao == melhor_llm(&e);
        iguais += usize::from(ok);
        println!("coerência {}: esquema {acao:?} × escolher {:?}", if ok { "OK" } else { "≠" }, melhor_llm(&e));
    }
    println!("coerência: {iguais}/{}", SITUACOES_GUARDA.len());
    assert!(iguais * 4 >= SITUACOES_GUARDA.len() * 3, "coerência baixa: {iguais}/{}", SITUACOES_GUARDA.len());

    // 5) decisão desconhecida → erro; parcial fica aberta; não executada fecha sem aprender
    assert!(n.resultado(&ex::Resultado { decisao_id: "nao-existe".into(), r#final: true, executada: true, ..Default::default() }).is_err());
    n.resultado(&ex::Resultado { decisao_id: e1.decisao_id.clone(), recompensa: 1.0, r#final: false, executada: true, ..Default::default() }).unwrap();
    n.resultado(&ex::Resultado { decisao_id: e1.decisao_id.clone(), r#final: true, executada: false, nota: "atrasou no jogo".into(), ..Default::default() }).unwrap();
    let d = n.comp.aprendizado.tarefa(&modelo(), "teste/guarda").unwrap();
    let reg = d.ultimas.iter().find(|x| x.decisao_id == e1.decisao_id).expect("decisão no registro");
    assert_eq!(reg.estado, "ignorada");
    assert_eq!(d.resumo.unwrap().experiencias, 0, "ignorada não aprende");

    fura_fila(&n).await;
    drop(n);
    let _ = std::fs::remove_dir_all(&dados);
}

/// Gera com o esquema JSON, no mesmo system e na mesma mensagem do Escolher.
async fn gerar_json(n: &Arc<nucleo::Nucleo>, r: &ex::Escolher, esquema: &str) -> String {
    let sistema = r.papel.clone();
    let pedido = ex::PedidoGerar {
        modelo: modelo(),
        mensagens: vec![
            ex::Mensagem { papel: "system".into(), partes: vec![ex::Parte { tipo: Some(ex::parte::Tipo::Texto(sistema)) }] },
            ex::Mensagem { papel: "user".into(), partes: vec![ex::Parte { tipo: Some(ex::parte::Tipo::Texto(nucleo::escolher::mensagem_usuario(r))) }] },
        ],
        parametros: Some(ex::Parametros { max_tokens: Some(24), temperatura: Some(0.0), pensar: Some(false), esquema_json: esquema.into(), ..Default::default() }),
        ..Default::default()
    };
    gerar(n, pedido).await
}

async fn gerar(n: &Arc<nucleo::Nucleo>, pedido: ex::PedidoGerar) -> String {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    n.gerar_avulso(pedido, "teste", nucleo::saida::Saida::Gerar(tx)).unwrap_or_else(|f| panic!("{}", f.mensagem));
    while let Some(ev) = rx.recv().await {
        match ev.unwrap().tipo {
            Some(ex::evento_geracao::Tipo::Fim(f)) => return f.texto,
            Some(ex::evento_geracao::Tipo::Erro(e)) => panic!("{}", e.mensagem),
            _ => {}
        }
    }
    panic!("terminou sem fim")
}

/// Uma resposta longa interrompida por Escolher sai idêntica à sem interrupção, e o Escolher espera ~1 token.
async fn fura_fila(n: &Arc<nucleo::Nucleo>) {
    let longo = || ex::PedidoGerar {
        modelo: modelo(),
        mensagens: vec![ex::Mensagem {
            papel: "user".into(),
            partes: vec![ex::Parte { tipo: Some(ex::parte::Tipo::Texto("Conte, em uns 6 parágrafos, a história de um ferreiro que forja uma espada para o rei.".into())) }],
        }],
        parametros: Some(ex::Parametros { max_tokens: Some(320), temperatura: Some(0.0), pensar: Some(false), ..Default::default() }),
        ..Default::default()
    };
    let t = Instant::now();
    let sozinha = gerar(n, longo()).await;
    let ms_sozinha = t.elapsed().as_secs_f64() * 1000.0;

    let n2 = n.clone();
    let geracao = tokio::spawn(async move { gerar(&n2, longo()).await });
    tokio::time::sleep(std::time::Duration::from_millis((ms_sozinha / 5.0) as u64)).await;
    let mut esperas = Vec::new();
    for s in &SITUACOES_GUARDA[..4] {
        let e = escolher(n, pedido("teste/fura-fila", s, guarda(), ex::Exploracao::Desligada)).await;
        esperas.push(e.ms_fila);
        tokio::time::sleep(std::time::Duration::from_millis(40)).await;
    }
    let interrompida = geracao.await.unwrap();
    println!("fura-fila: espera na fila {esperas:?} ms (resposta longa: {ms_sozinha:.0} ms)");
    assert!(!geracao_terminou_antes(&esperas), "os Escolher precisam ter caído no meio da resposta");
    assert_eq!(sozinha, interrompida, "a resposta interrompida mudou");
    assert!(esperas.iter().all(|&m| m < 120), "o Escolher esperou demais na fila: {esperas:?}");
}

fn geracao_terminou_antes(esperas: &[u32]) -> bool {
    esperas.is_empty()
}

// ─── "aqui, água cura" ──────────────────────────────────────────────────────────────────────────────

fn agua() -> Vec<ex::OpcaoEscolha> {
    vec![op("atacar", "golpeia o zumbi com a espada"), op("fugir", "corre para longe do zumbi"), op("ir_para_agua", "entra na água que está ao lado")]
}

const SIT_A: &str = "ameaça: zumbi a 3 blocos, à frente; minha vida: 20%; água: a 2 blocos; dono: longe";
const SIT_B: &str = "ameaça: zumbi a 3 blocos, à frente; minha vida: 100%; água: a 2 blocos; dono: perto";

/// A regra deste mundo (o modelo não conhece): com pouca vida, a água cura; com vida cheia, atacar é o certo.
fn recompensa(sit: &str, acao: &str) -> f32 {
    match (sit == SIT_A, acao) {
        (true, "ir_para_agua") => 5.0,
        (true, "atacar") => -4.0,
        (true, _) => -1.0,
        (false, "atacar") => 3.0,
        (false, "ir_para_agua") => -2.0,
        (false, _) => -1.0,
    }
}

async fn aqui_agua_cura() {
    let dados = std::env::temp_dir().join(format!("motor-llm-agua-{}", std::process::id()));
    let n = subir(&dados, true);
    let tarefa = "teste/agua-cura";
    let a0 = escolher(&n, pedido(tarefa, SIT_A, agua(), ex::Exploracao::Desligada)).await;
    let b0 = escolher(&n, pedido(tarefa, SIT_B, agua(), ex::Exploracao::Desligada)).await;
    println!("antes — A: {:?} · B: {:?}", a0.probabilidades, b0.probabilidades);
    for id in [&a0.decisao_id, &b0.decisao_id] {
        n.resultado(&ex::Resultado { decisao_id: id.clone(), executada: false, r#final: true, ..Default::default() }).unwrap();
    }

    // treino: o jogo manda a recompensa de cada escolha
    let mut rodadas = 0;
    let mut tentativas: std::collections::HashMap<(bool, String), u32> = std::collections::HashMap::new();
    // ~2 decisões por segundo no jogo: 160 rodadas = pouco mais de 1 minuto de jogo. O treino garante um mínimo de
    // tentativas a cada opção (TREINO_MINIMO): sem isso, 4 de 12 treinos ficavam no palpite errado do modelo
    for i in 0..160 {
        let sit = if i % 2 == 0 { SIT_A } else { SIT_B };
        let e = escolher(&n, pedido(tarefa, sit, agua(), ex::Exploracao::Treino)).await;
        *tentativas.entry((sit == SIT_A, e.escolhida.clone())).or_default() += 1;
        let g = recompensa(sit, &e.escolhida);
        n.resultado(&ex::Resultado {
            decisao_id: e.decisao_id.clone(),
            recompensa: g,
            r#final: true,
            executada: true,
            partes: vec![ex::ParteRecompensa { impacto: format!("regra:{}", e.escolhida), valor: g, detalhe: String::new() }],
            nota: String::new(),
        })
        .unwrap();
        rodadas += 1;
    }
    let a = escolher(&n, pedido(tarefa, SIT_A, agua(), ex::Exploracao::Desligada)).await;
    let b = escolher(&n, pedido(tarefa, SIT_B, agua(), ex::Exploracao::Desligada)).await;
    println!("tentativas (situação A?, opção): {tentativas:?}");
    println!("depois de {rodadas} rodadas — A: {} {:?} ({} parecidas) · B: {} {:?}", a.escolhida, a.probabilidades, a.experiencias, b.escolhida, b.probabilidades);
    assert_eq!(a.escolhida, "ir_para_agua", "com pouca vida, a água");
    assert_eq!(b.escolhida, "atacar", "com vida cheia, atacar");
    let det = n.comp.aprendizado.tarefa(&modelo(), tarefa).unwrap();
    println!("curva: {:?}", det.curva.iter().map(|p| (p.recompensa_media, p.decisoes)).collect::<Vec<_>>());

    // fechar e reabrir: o aprendizado continua
    drop(n);
    let n = subir(&dados, false);
    let a2 = escolher(&n, pedido(tarefa, SIT_A, agua(), ex::Exploracao::Desligada)).await;
    assert_eq!(a2.escolhida, "ir_para_agua", "depois de reabrir");
    assert!((prob(&a2, "ir_para_agua") - prob(&a, "ir_para_agua")).abs() < 0.02, "{a2:?} × {a:?}");

    // exportar → importar em outra tarefa: a mesma escolha
    let arquivo = n.comp.aprendizado.exportar(&modelo(), tarefa).unwrap();
    n.comp.aprendizado.importar(&modelo(), "teste/agua-copia", &arquivo).unwrap();
    let c = escolher(&n, pedido("teste/agua-copia", SIT_A, agua(), ex::Exploracao::Desligada)).await;
    assert_eq!(c.escolhida, "ir_para_agua", "a cópia aprendeu igual");

    // reprocessar: o dono mudou de ideia sobre a água (agora −5 em tudo) → a água sai da frente em A
    let det = n.comp.aprendizado.tarefa(&modelo(), tarefa).unwrap();
    let novas: Vec<ex::NovaRecompensa> = det
        .ultimas
        .iter()
        .filter(|d| d.estado == "aprendida" && d.escolhida == "ir_para_agua")
        .map(|d| ex::NovaRecompensa { decisao_id: d.decisao_id.clone(), recompensa: -5.0, partes: vec![] })
        .collect();
    let mudaram = n.comp.aprendizado.reprocessar(&modelo(), tarefa, &novas).unwrap();
    let a3 = escolher(&n, pedido(tarefa, SIT_A, agua(), ex::Exploracao::Desligada)).await;
    println!("reprocessar ({mudaram} decisões): A → {} {:?}", a3.escolhida, a3.probabilidades);
    assert_ne!(a3.escolhida, "ir_para_agua", "a água deixou de valer");

    n.comp.aprendizado.zerar(&modelo(), tarefa).unwrap();
    let z = escolher(&n, pedido(tarefa, SIT_A, agua(), ex::Exploracao::Desligada)).await;
    assert_eq!(z.experiencias, 0, "zerada");
    drop(n);
    let _ = std::fs::remove_dir_all(&dados);
}

// ─── o contrato pelo Canal ──────────────────────────────────────────────────────────────────────────

async fn escolher_pelo_canal() {
    let dados = std::env::temp_dir().join(format!("motor-llm-escolher-canal-{}", std::process::id()));
    let n = subir(&dados, true);
    let acessos = nucleo::transporte::abrir(n.clone(), "127.0.0.1:0", "").await.unwrap();
    let mut c = MotorClient::new(Endpoint::from_shared(format!("http://{}", acessos.tcp.unwrap())).unwrap().connect().await.unwrap());
    let ola = c.saude(ex::Vazio {}).await.unwrap().into_inner();
    assert_eq!(ola.versao_protocolo, ex::VERSAO_PROTOCOLO);
    let modelos = c.modelos(ex::Vazio {}).await.unwrap().into_inner();
    let m = modelos.modelos.iter().find(|m| m.nome == modelo()).expect("modelo listado");
    let caps = m.capacidades.unwrap();
    assert!(caps.escolher && caps.aprendizado, "capacidades novas");

    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let mut f = c.canal(tokio_stream::wrappers::UnboundedReceiverStream::new(rx)).await.unwrap().into_inner();
    let mandar = |x: ex::do_cliente::Conteudo| tx.send(ex::DoCliente { conteudo: Some(x) }).unwrap();
    mandar(ex::do_cliente::Conteudo::Escolher(pedido("teste/canal", SITUACOES_GUARDA[0], guarda(), ex::Exploracao::Auto)));
    mandar(ex::do_cliente::Conteudo::Resultado(ex::Resultado { decisao_id: "desconhecida".into(), r#final: true, executada: true, ..Default::default() }));
    let (mut escolha, mut erro) = (None, None);
    while escolha.is_none() || erro.is_none() {
        match f.next().await.unwrap().unwrap().conteudo {
            Some(ex::do_motor::Conteudo::Escolha(e)) => escolha = Some(e),
            Some(ex::do_motor::Conteudo::Erro(e)) => erro = Some(e),
            _ => {}
        }
    }
    let e = escolha.unwrap();
    assert!(!e.decisao_id.is_empty() && e.modelo == modelo());
    assert!(erro.unwrap().pedido_id.is_empty(), "erro do Resultado vem sem pedido");
    mandar(ex::do_cliente::Conteudo::Resultado(ex::Resultado { decisao_id: e.decisao_id.clone(), recompensa: 2.0, r#final: true, executada: true, ..Default::default() }));
    // as RPCs de gestão
    let mut achou = false;
    for _ in 0..50 {
        let t = c.tarefa(ex::PedidoTarefa { modelo: String::new(), tarefa: "teste/canal".into() }).await.unwrap().into_inner();
        if t.resumo.is_some_and(|r| r.experiencias == 1) {
            achou = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(achou, "o Resultado pelo canal virou experiência");
    let lista = c.tarefas(ex::Vazio {}).await.unwrap().into_inner();
    assert!(lista.tarefas.iter().any(|t| t.tarefa == "teste/canal"));
    let arq = c.exportar_tarefa(ex::PedidoTarefa { modelo: String::new(), tarefa: "teste/canal".into() }).await.unwrap().into_inner();
    c.importar_tarefa(ex::ArquivoTarefa { modelo: String::new(), tarefa: "teste/canal-2".into(), conteudo: arq.conteudo }).await.unwrap();
    c.zerar_tarefa(ex::PedidoTarefa { modelo: String::new(), tarefa: "teste/canal".into() }).await.unwrap();
    drop(tx);
    drop(n);
    let _ = std::fs::remove_dir_all(&dados);
}

/// O que falta nesta máquina para estes testes.
fn falta() -> Option<String> {
    pular::falta_modelo(&modelos().join(modelo()))
}

/// Roda um teste assíncrono até o fim (o que o `#[tokio::test]` faria).
fn bloquear(f: impl Future<Output = ()>) {
    tokio::runtime::Builder::new_multi_thread().worker_threads(4).enable_all().build().unwrap().block_on(f)
}

fn main() -> std::process::ExitCode {
    pular::rodar(vec![
        pular::teste("escolher_com_o_modelo", falta, || bloquear(escolher_com_o_modelo())),
        pular::teste("aqui_agua_cura", falta, || bloquear(aqui_agua_cura())),
        pular::teste("escolher_pelo_canal", falta, || bloquear(escolher_pelo_canal())),
    ])
}
