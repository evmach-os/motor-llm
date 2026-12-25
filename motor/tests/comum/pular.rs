//! Testes que dependem de algo da máquina (um modelo baixado, uma placa): quando falta, aparecem como **ignored** com o
//! motivo — nem falham, nem passam em silêncio. O `libtest` do Rust não sabe pular em tempo de execução; por isso os
//! arquivos que usam isto têm `harness = false` no Cargo.toml e um `main` que lista os testes (`libtest-mimic`: os mesmos
//! filtros e opções do `cargo test`).
//!
//! Usado também pelos testes do núcleo (`#[path = "../../motor/tests/comum/pular.rs"]`).

use libtest_mimic::{Arguments, Completion, Trial};
use std::path::Path;

/// `falta` diz o que está faltando agora (`None` = pode rodar).
pub fn teste(nome: &str, falta: fn() -> Option<String>, corpo: fn()) -> Trial {
    Trial::ignorable_test(nome, move || match falta() {
        Some(f) => Ok(Completion::ignored_with(format!("PULADO: {f}"))),
        None => {
            corpo();
            Ok(Completion::Completed)
        }
    })
}

pub fn rodar(testes: Vec<Trial>) -> std::process::ExitCode {
    libtest_mimic::run(&Arguments::from_args(), testes).exit_code()
}

/// O que falta para usar o modelo desta pasta.
#[allow(dead_code)]
pub fn falta_modelo(pasta: &Path) -> Option<String> {
    falta_arquivo(&pasta.join("config.json"), "o modelo não está baixado")
}

#[allow(dead_code)]
pub fn falta_arquivo(arquivo: &Path, frase: &str) -> Option<String> {
    (!arquivo.exists()).then(|| format!("{frase} ({})", arquivo.display()))
}

#[allow(dead_code)]
pub fn falta_placa() -> Option<String> {
    motor::placas().is_empty().then(|| "sem placa NVIDIA compatível".into())
}
