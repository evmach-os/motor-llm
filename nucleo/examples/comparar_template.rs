//! Fidelidade do template: monta a conversa como o motor monta (system com a regra de uso, a chamada da
//! calculadora e o resultado) e renderiza pelo motor; grava o JSON de entrada, para o transformers renderizar
//! o mesmo e comparar caractere a caractere (`ferramentas/comparar_template.py`).
//!
//!   cargo run --release -p nucleo --example comparar_template -- <pasta do modelo> <saida.json> <saida.txt>
use nucleo::sessao::{Mensagem, mensagens_template, ferramentas_template};
use protocolo::externo as ex;

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let pasta = std::path::Path::new(&a[1]);
    let ativas = nucleo::internas::TODAS;
    let ferramentas: Vec<ex::Ferramenta> = ativas.iter().filter_map(|n| nucleo::internas::definicao(n)).collect();
    let system = format!("Você é Bruna, a ferreira.\n\n{}", nucleo::internas::regra_de_uso(&ativas));
    let mut assistente = Mensagem::texto("assistant", "");
    assistente.chamadas = vec![ex::ChamadaFerramenta {
        chamada_id: "p-1-1".into(),
        nome: "calculadora".into(),
        argumentos_json: r#"{"expressao":"1234 * 5678"}"#.into(),
        ..Default::default()
    }];
    let mut resultado = Mensagem::texto("tool", r#"{"expressao":"1234 * 5678","resultado":7006652}"#);
    resultado.chamada_id = "p-1-1".into();
    resultado.nome_ferramenta = "calculadora".into();
    let msgs = vec![Mensagem::texto("user", "Quanto é 1234 × 5678? Açaí <b>"), assistente, resultado];
    let conversa = mensagens_template(&system, &msgs);
    let tools = ferramentas_template(&ferramentas);
    std::fs::write(&a[2], serde_json::to_vec_pretty(&serde_json::json!({ "messages": conversa, "tools": tools }))?)?;
    let t = motor::template::Template::carregar(pasta)?;
    std::fs::write(&a[3], t.render(&conversa, tools.as_ref(), false, true)?)?;
    Ok(())
}
