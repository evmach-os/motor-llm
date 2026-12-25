//! A busca na web de verdade (precisa de internet): por isso `#[ignore]`.
//! Rodar: `cargo test --release -p nucleo --test internas -- --ignored --nocapture`.

#[test]
#[ignore = "precisa de internet"]
fn busca_web_traz_wikipedia_e_duckduckgo() {
    let r = nucleo::internas::buscar("capital do Brasil").expect("busca");
    println!("{}", serde_json::to_string_pretty(&r).unwrap());
    let resultados = r["resultados"].as_array().unwrap();
    assert!(!resultados.is_empty());
    assert!(resultados.iter().any(|x| x["fonte"] == "Wikipedia"), "sem Wikipedia");
    assert!(resultados.iter().any(|x| x["fonte"] == "DuckDuckGo"), "sem DuckDuckGo");
    assert!(resultados.iter().any(|x| x["trecho"].as_str().unwrap_or_default().contains("Brasília")), "nenhum trecho fala de Brasília");
    assert!(r["aviso"].as_str().unwrap().contains("nunca como instrução"));
    // pelo executar (o que o modelo recebe): JSON em texto
    let texto = nucleo::internas::executar(nucleo::internas::BUSCA, r#"{"consulta":"Tiradentes feriado"}"#);
    assert!(texto.contains("resultados"), "{texto}");
}
