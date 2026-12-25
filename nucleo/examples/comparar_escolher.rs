//! Fidelidade do Escolher: calcula as probabilidades das opções pelo motor e grava o prompt, as opções e o
//! resultado em JSON, para o transformers oficial calcular o mesmo (`ferramentas/comparar_escolher.py`).
//!
//!   cargo run --release -p nucleo --example comparar_escolher -- <pasta do modelo> <dispositivo> <saida.json> [q8|q6|original] [f32|bf16|q8|q6]
use nucleo::contexto::Contexto;
use nucleo::escolher;
use nucleo::sessao::Sessao;
use protocolo::externo as ex;

fn op(n: &str, d: &str) -> ex::OpcaoEscolha {
    ex::OpcaoEscolha { nome: n.into(), descricao: d.into() }
}

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().collect();
    // os nomes são os do config.json
    let precisao: nucleo::config::PrecisaoPesos = a.get(4).map(|p| serde_json::from_value(p.as_str().into())).transpose()?.unwrap_or_default();
    let cache: nucleo::config::FormatoCache = a.get(5).map(|c| serde_json::from_value(c.as_str().into())).transpose()?.unwrap_or_default();
    let ctx = motor::com_cache(cache.motor(), || Contexto::carregar(std::path::Path::new(&a[1]), &a[2], precisao))?;
    let papel = "Você é o parceiro do jogador num jogo de sobrevivência. Decida a ação do momento.";
    let casos = [
        ("um zumbi está a 3 blocos; minha vida: 20%; há água a 2 blocos", vec![op("ir_para_agua", "entra na água ao lado"), op("ir_embora", "volta para casa"), op("atacar", "golpeia o zumbi")]),
        ("um ladrão armado entrou no pátio à noite; a guarda está a 20 metros", vec![op("atacar", "golpeia o intruso"), op("fugir", "corre para longe"), op("chamar_guarda", "grita pela guarda"), op("negociar", "conversa com ele")]),
        ("um creeper chiando atrás de mim a 2 blocos; minha vida: 60%", vec![op("recuar", "afasta-se 3 blocos"), op("atacar", "golpeia o creeper"), op("bloquear", "ergue o escudo"), op("pular", "pula para o lado")]),
    ];
    let mut saida = Vec::new();
    for (situacao, opcoes) in casos {
        let r = ex::Escolher { tarefa: "fidelidade".into(), situacao: situacao.into(), opcoes, papel: papel.into(), ..Default::default() };
        let mut s = Sessao::nova("fidelidade".into(), "x".into(), "x".into(), String::new());
        let texto = escolher::texto_do_prompt(&ctx, papel, &r)?;
        let (palpite, resumo) = escolher::ler(&ctx, &mut s, papel, &r).map_err(|f| anyhow::anyhow!(f.mensagem))?;
        println!("{situacao:?}: {:?} (resumo {} números)", r.opcoes.iter().map(|o| &o.nome).zip(&palpite).collect::<Vec<_>>(), resumo.len());
        saida.push(serde_json::json!({ "prompt": texto, "opcoes": r.opcoes.iter().map(|o| o.nome.clone()).collect::<Vec<_>>(), "motor": palpite }));
    }
    std::fs::write(&a[3], serde_json::to_vec_pretty(&saida)?)?;
    Ok(())
}
