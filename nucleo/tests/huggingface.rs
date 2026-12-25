//! A busca e a conferência contra o Hugging Face DE VERDADE (precisa de internet): por isso `#[ignore]`.
//! Rodar: `cargo test --release -p nucleo --test huggingface -- --ignored --nocapture`.

use nucleo::huggingface::{Maquina, Veredito, buscar, detalhar};

/// A máquina de referência (a do dono): 48 GB de RAM, RTX 3080 Ti de 12 GB.
fn maquina() -> Maquina {
    Maquina { ram_total: 48_000_000_000, placas: vec![("gpu:0".into(), "RTX 3080 Ti".into(), 12_884_901_888)], preferido: "gpu:0".into() }
}

fn pasta_vazia() -> std::path::PathBuf {
    std::env::temp_dir().join("motor-llm-teste-hf-sem-modelos")
}

#[test]
#[ignore = "precisa de internet"]
fn so_os_que_rodam() {
    let r = buscar("Qwen3.5", true, None, &maquina(), &pasta_vazia()).expect("busca");
    for a in &r {
        println!("{:55} {:?} {} {}", a.repositorio, a.veredito, a.onde, a.motivo);
    }
    assert!(r.iter().all(|a| a.veredito != Veredito::NaoRoda), "com 'só os que rodam' não pode vir quem não roda");
    for (repo, onde) in [("Qwen/Qwen3.5-2B", "gpu:0"), ("Qwen/Qwen3.5-4B", "gpu:0"), ("Qwen/Qwen3.5-9B", "gpu:0"), ("Qwen/Qwen3.5-27B", "cpu")] {
        let a = r.iter().find(|a| a.repositorio == repo).unwrap_or_else(|| panic!("{repo} não veio na busca"));
        assert_eq!((a.veredito, a.onde.as_str()), (Veredito::Roda, onde), "{repo}: {}", a.motivo);
        assert!(a.bytes_download > 1_000_000_000 && a.parametros > 1_000_000_000 && a.licenca == "apache-2.0", "{repo}: {a:?}");
    }
}

#[test]
#[ignore = "precisa de internet"]
fn busca_geral_diz_por_que_nao_roda() {
    let r = buscar("gemma-4", false, None, &maquina(), &pasta_vazia()).expect("busca");
    let motivo = |repo: &str| r.iter().find(|a| a.repositorio == repo).map(|a| (a.veredito, a.motivo.clone()));
    let (v, m) = motivo("google/gemma-4-26B-A4B-it").expect("26B na busca");
    assert!(v == Veredito::NaoRoda && m.contains("MoE"), "{m}");
    let (v, m) = motivo("google/gemma-4-E4B-it").expect("E4B na busca");
    assert_eq!(v, Veredito::Roda, "{m}");
}

#[test]
#[ignore = "precisa de internet"]
fn pelo_nome_e_pelo_endereco() {
    let m = maquina();
    let a = detalhar("Qwen/Qwen3.5-27B-FP8", None, &m, &pasta_vazia()).unwrap();
    assert!(a.veredito == Veredito::NaoRoda && a.motivo.contains("fp8"), "{}", a.motivo);
    let a = detalhar("Qwen/Qwen3.5-397B-A17B", None, &m, &pasta_vazia()).unwrap();
    assert!(a.veredito == Veredito::NaoRoda && a.motivo.contains("qwen3_5_moe"), "{}", a.motivo);
    let r = buscar("https://huggingface.co/Qwen/Qwen3.5-2B/tree/main", true, None, &m, &pasta_vazia()).unwrap();
    assert_eq!(r.len(), 1);
    assert_eq!((r[0].repositorio.as_str(), r[0].veredito), ("Qwen/Qwen3.5-2B", Veredito::Roda));
    assert!(r[0].onde_texto.contains("RTX 3080 Ti"), "{}", r[0].onde_texto);
    let e = detalhar("nao-existe-motor-llm/nada", None, &m, &pasta_vazia()).unwrap_err();
    assert!(e.contains("não achei"), "{e}");
    // grande demais para a máquina: roda no motor, mas não cabe
    let pequena = Maquina { ram_total: 8_000_000_000, placas: vec![], preferido: "cpu".into() };
    let a = detalhar("Qwen/Qwen3.5-9B", None, &pequena, &pasta_vazia()).unwrap();
    assert_eq!(a.veredito, Veredito::NaoCabe, "{}", a.motivo);
    assert!(a.motivo.contains("maior que a RAM"), "{}", a.motivo);
}
