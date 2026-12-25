//! Mede o nível "Escolher" contra a decisão escrita (geração por esquema), no mesmo prompt:
//! - Escolher: a 1ª chamada (sessão derivada nova), as seguintes (mesma lista de ações: só a situação é lida) e
//!   com a lista de ações mudando;
//! - escrever só a ação (`{"acao": …}`) e a decisão completa (ação + fala), como o modbridge fazia.
//!
//!   cargo run --release -p nucleo --example medir_escolher -- <modelo> <cpu|gpu:0> [saida.json]
use nucleo::config::{Config, ConfigModelo, Dados, Residencia};
use nucleo::escolher::Resposta;
use protocolo::externo as ex;
use serde_json::json;
use std::sync::Arc;
use std::time::Instant;

fn op(n: &str, d: &str) -> ex::OpcaoEscolha {
    ex::OpcaoEscolha { nome: n.into(), descricao: d.into() }
}

fn acoes() -> Vec<ex::OpcaoEscolha> {
    vec![
        op("atacar", "golpeia a ameaça mais próxima"),
        op("recuar", "afasta-se 3 blocos da ameaça"),
        op("bloquear", "ergue o escudo"),
        op("ir_para_agua", "entra na água mais próxima"),
        op("pular", "pula para o lado"),
        op("arco", "atira uma flecha"),
        op("fugir", "corre para longe do perigo"),
        op("nada", "continua o que estava fazendo"),
    ]
}

const SITUACOES: [&str; 10] = [
    "ameaça: creeper (hostil) a 2–4 blocos, atrás, chiando; minha vida: 30–60%; dono: a 4–8 blocos, vida 60–100%, sem ser atacado; mão: espada; escudo: sim; lugar: superfície, noite",
    "ameaça: zumbi (hostil) a 0–2 blocos, à frente; minha vida: 60–100%; dono: a 0–4 blocos, vida 60–100%, sem ser atacado; mão: espada; escudo: sim; lugar: superfície, noite",
    "ameaça: esqueleto (hostil) a 8–16 blocos, à frente; minha vida: 60–100%; dono: a 4–8 blocos, vida 30–60%, sendo atacado; mão: arco; escudo: não; lugar: superfície, dia",
    "ameaça: enderman (provocável) a 2–4 blocos, à frente, irritado; minha vida: 60–100%; dono: a 8–16 blocos, vida 60–100%, sem ser atacado; mão: espada; escudo: sim; lugar: caverna",
    "ameaça: aranha (hostil) a 2–4 blocos, à frente; minha vida: 0–30%; dono: a 0–4 blocos, vida 60–100%, sem ser atacado; mão: nada; escudo: não; lugar: superfície, noite",
    "ameaça: nenhuma; minha vida: 60–100%; dono: a 0–4 blocos, vida 60–100%, sem ser atacado; mão: picareta; escudo: sim; lugar: caverna",
    "ameaça: bruxa (hostil) a 4–8 blocos, à frente; minha vida: 30–60%; dono: a 4–8 blocos, vida 30–60%, sendo atacado; mão: espada; escudo: sim; lugar: pântano, noite",
    "ameaça: zumbi afogado (hostil) a 2–4 blocos, na água; minha vida: 60–100%; dono: a 0–4 blocos, vida 60–100%, sem ser atacado; mão: espada; escudo: não; lugar: praia, dia",
    "ameaça: creeper (hostil) a 0–2 blocos, à frente, chiando; minha vida: 60–100%; dono: a 0–4 blocos, vida 60–100%, sem ser atacado; mão: espada; escudo: sim; lugar: superfície, dia",
    "ameaça: lobo (provocável) a 2–4 blocos, à frente, irritado; minha vida: 30–60%; dono: a 4–8 blocos, vida 60–100%, sem ser atacado; mão: machado; escudo: não; lugar: floresta, dia",
];

const PAPEL: &str = "Você é o parceiro do jogador no Minecraft. Proteja o dono e a si mesmo. Escolha a tática dos próximos segundos.";

fn pedido(s: &str, opcoes: Vec<ex::OpcaoEscolha>) -> ex::Escolher {
    ex::Escolher { tarefa: "medida/combate".into(), situacao: s.into(), opcoes, papel: PAPEL.into(), exploracao: ex::Exploracao::Desligada as i32, ..Default::default() }
}

async fn escolher(n: &nucleo::Nucleo, r: ex::Escolher) -> (ex::Escolha, f64) {
    let t = Instant::now();
    let (tx, rx) = tokio::sync::oneshot::channel();
    n.escolher(r, Resposta::Direta(tx)).unwrap_or_else(|f| panic!("{}", f.mensagem));
    let e = rx.await.unwrap().unwrap_or_else(|f| panic!("{}", f.mensagem));
    (e, t.elapsed().as_secs_f64() * 1000.0)
}

async fn gerar(n: &Arc<nucleo::Nucleo>, modelo: &str, s: &str, esquema: &str, max: u32) -> (String, f64) {
    let r = pedido(s, acoes());
    let pedido = ex::PedidoGerar {
        modelo: modelo.into(),
        mensagens: vec![
            ex::Mensagem { papel: "system".into(), partes: vec![ex::Parte { tipo: Some(ex::parte::Tipo::Texto(PAPEL.into())) }] },
            ex::Mensagem { papel: "user".into(), partes: vec![ex::Parte { tipo: Some(ex::parte::Tipo::Texto(nucleo::escolher::mensagem_usuario(&r))) }] },
        ],
        parametros: Some(ex::Parametros { max_tokens: Some(max), temperatura: Some(0.0), pensar: Some(false), esquema_json: esquema.into(), ..Default::default() }),
        ..Default::default()
    };
    let t = Instant::now();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    n.gerar_avulso(pedido, "medida", nucleo::saida::Saida::Gerar(tx)).unwrap_or_else(|f| panic!("{}", f.mensagem));
    while let Some(ev) = rx.recv().await {
        if let Some(ex::evento_geracao::Tipo::Fim(f)) = ev.unwrap().tipo {
            return (f.texto, t.elapsed().as_secs_f64() * 1000.0);
        }
    }
    panic!("sem fim")
}

fn mediana(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

#[tokio::main(flavor = "multi_thread")]
async fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (modelo, disp) = (a[1].clone(), a[2].clone());
    let dados = std::env::temp_dir().join(format!("motor-llm-medir-escolher-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dados);
    let dados = Dados::resolver(Some(dados)).unwrap();
    let pasta = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../portable/dados/modelos").canonicalize().unwrap();
    let mut cfg = Config { pasta_modelos: pasta.to_string_lossy().into(), modelo_padrao: modelo.clone(), ..Config::default() };
    cfg.modelos.clear();
    let res = if disp == "cpu" { Residencia::Ram } else { Residencia::Vram };
    cfg.modelos.insert(modelo.clone(), ConfigModelo { dispositivo: disp.clone(), residencia: res, pre_carregar: false, ..ConfigModelo::default() });
    dados.gravar_config(&cfg).unwrap();
    let n = nucleo::Nucleo::iniciar(dados).unwrap();

    // aquece: carrega o modelo e o analisador do esquema
    let (e0, ms0) = escolher(&n, pedido(SITUACOES[0], acoes())).await;
    println!("1ª chamada (carga + sessão derivada nova): {ms0:.0} ms → {}", e0.escolhida);
    let so_acao = format!(
        r#"{{"type":"object","properties":{{"acao":{{"type":"string","enum":[{}]}}}},"required":["acao"],"additionalProperties":false}}"#,
        acoes().iter().map(|o| format!("{:?}", o.nome)).collect::<Vec<_>>().join(",")
    );
    let completa = format!(
        r#"{{"type":"object","properties":{{"acao":{{"type":"string","enum":[{}]}},"fala":{{"type":"string"}}}},"required":["acao","fala"],"additionalProperties":false}}"#,
        acoes().iter().map(|o| format!("{:?}", o.nome)).collect::<Vec<_>>().join(",")
    );
    let _ = gerar(&n, &modelo, SITUACOES[0], &so_acao, 24).await;

    let (mut t_esc, mut t_calc, mut t_acao, mut t_compl) = (vec![], vec![], vec![], vec![]);
    for s in SITUACOES {
        let (e, ms) = escolher(&n, pedido(s, acoes())).await;
        t_esc.push(ms);
        t_calc.push(f64::from(e.ms_calculo));
        let (_, ms_a) = gerar(&n, &modelo, s, &so_acao, 24).await;
        t_acao.push(ms_a);
        let (_, ms_c) = gerar(&n, &modelo, s, &completa, 96).await;
        t_compl.push(ms_c);
        println!("{} ({:.0}%) · escolher {ms:.0} ms · só a ação {ms_a:.0} ms · decisão completa {ms_c:.0} ms", e.escolhida, e.probabilidades[0].p * 100.0);
    }
    // a lista de ações muda a cada chamada (tira uma ação): a parte estável é lida de novo
    let mut t_lista = vec![];
    for (i, s) in SITUACOES.iter().enumerate() {
        let mut ops = acoes();
        ops.remove(i % ops.len());
        let (_, ms) = escolher(&n, pedido(s, ops)).await;
        t_lista.push(ms);
    }
    let r = json!({
        "modelo": modelo, "dispositivo": disp,
        "primeira_ms": ms0,
        "escolher_ms": mediana(t_esc.clone()), "escolher_calculo_ms": mediana(t_calc.clone()), "escolher_max_ms": t_esc.iter().cloned().fold(0.0, f64::max),
        "escolher_lista_mudando_ms": mediana(t_lista.clone()),
        "so_acao_ms": mediana(t_acao.clone()), "decisao_completa_ms": mediana(t_compl.clone()),
    });
    println!("{}", serde_json::to_string_pretty(&r).unwrap());
    if let Some(saida) = a.get(3) {
        let mut todos: Vec<serde_json::Value> = std::fs::read(saida).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        todos.retain(|x| !(x["modelo"] == r["modelo"] && x["dispositivo"] == r["dispositivo"]));
        todos.push(r);
        std::fs::write(saida, serde_json::to_vec_pretty(&todos).unwrap()).unwrap();
    }
}
