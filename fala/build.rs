//! Compila o whisper.cpp vendorizado (`whisper.cpp/`, ver `LEIA-ME.md`) com o compilador C++ que o Rust já usa no
//! Windows. Sem cmake, sem libclang, sem DLL: vai estático no executável. Só o backend de CPU — nada de VRAM.
use std::path::{Path, PathBuf};

fn fontes(pasta: &Path, extensao: &str) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> =
        std::fs::read_dir(pasta).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e == extensao)).collect();
    v.sort();
    v
}

fn main() {
    let raiz = Path::new("whisper.cpp");
    let ggml = raiz.join("ggml/src");
    let cpu = ggml.join("ggml-cpu");
    let pastas = [ggml.clone(), cpu.clone(), cpu.join("arch/x86"), cpu.join("amx"), cpu.join("llamafile"), cpu.join("tiled")];
    // o cmake geraria este cabeçalho
    let gerados = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    std::fs::write(gerados.join("ggml-version.h"), "#pragma once\n#define GGML_VERSION \"1.0.0\"\n#define GGML_COMMIT \"whisper.cpp-1.9.6\"\n").unwrap();
    let msvc = std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    let base = || {
        let mut b = cc::Build::new();
        b.include(raiz.join("include")).include(raiz.join("ggml/include")).include(&ggml).include(&cpu).include(raiz.join("src")).include(&gerados);
        b.define("GGML_USE_CPU", None);
        b.define("WHISPER_VERSION", "\"1.9.6\"").define("GGML_USE_LLAMAFILE", None);
        b.define("_CRT_SECURE_NO_WARNINGS", None).define("NOMINMAX", None);
        // sempre otimizado: sem isto, `cargo test` em debug transcreve dezenas de vezes mais devagar
        b.opt_level(3).define("NDEBUG", None).warnings(false);
        if msvc {
            // o MSVC só define __AVX2__; FMA e F16C vêm junto em toda CPU com AVX2, mas o ggml quer ver as macros
            b.flag("/arch:AVX2").flag("/utf-8").flag("/bigobj").define("__FMA__", None).define("__F16C__", None);
        } else {
            b.flag("-mavx2").flag("-mfma").flag("-mf16c");
        }
        b
    };
    let mut c = base();
    c.std("c11");
    let mut cpp = base();
    cpp.cpp(true).std("c++17");
    for p in &pastas {
        println!("cargo:rerun-if-changed={}", p.display());
        c.files(fontes(p, "c"));
        // carregar backend por DLL e perguntar à CPU por DLL: não se aplicam ao executável estático
        cpp.files(fontes(p, "cpp").into_iter().filter(|f| !f.ends_with("cpu-feats.cpp")));
    }
    cpp.file(raiz.join("src/whisper.cpp")).file("src/ponte.cpp");
    println!("cargo:rerun-if-changed=src/ponte.cpp");
    cpp.compile("fala_whisper_cpp");
    c.compile("fala_ggml_c");
    if msvc {
        println!("cargo:rustc-link-lib=advapi32"); // ggml-cpu lê o nome da CPU no registro
    }
}
