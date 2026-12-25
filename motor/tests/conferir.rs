//! A conferência pelo `config.json` (sem os pesos), que decide na busca de modelos se um repositório do
//! Hugging Face roda neste motor ANTES de baixar. Os arquivos em `configs/` são os `config.json` reais.

use motor::arquiteturas::conferir;

fn ler(nome: &str) -> serde_json::Value {
    let caminho = format!("{}/tests/configs/{nome}.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(&caminho).unwrap_or_else(|e| panic!("{caminho}: {e}"))).unwrap()
}

#[test]
fn rodam() {
    for nome in [
        "google_gemma-4-E2B-it",
        "google_gemma-4-E4B-it",
        "google_gemma-4-E2B-it-qat-mobile-transformers",
        "Qwen_Qwen3.5-0.8B",
        "Qwen_Qwen3.5-2B",
        "Qwen_Qwen3.5-4B",
        "Qwen_Qwen3.5-9B",
        "Qwen_Qwen3.5-27B",
        "LiquidAI_LFM3-1.7B",
        // família do Llama
        "unsloth_Llama-3.2-1B-Instruct",
        "nvidia_Llama-3.1-Nemotron-Nano-4B-v1.1",
        "ibm-granite_granite-4.0-1b",
        "ibm-granite_granite-4.2-3b",
        "ibm-granite_granite-4.2-8b",
        "mistralai_Ministral-3-3B-Instruct-2512-BF16",
        "mistralai_Ministral-3-8B-Instruct-2512-BF16",
        // Nemotron 3.5 Bolt (NVIDIA): Gemma 4 por dentro
        "nvidia_NVIDIA-Nemotron-3.5-Bolt-E2B-BF16",
        "nvidia_NVIDIA-Nemotron-3.5-Bolt-E4B-BF16",
        // Qwen3 denso (família do Llama, com RMSNorm por cabeça no Q e no K) e o Tucano 3 (RoPE linear ×4)
        "Qwen_Qwen3-0.6B",
        "Qwen_Qwen3-8B",
        "Qwen_Qwen3-4B-Instruct-2507",
        "Polygl0t_Tucano3-0.5B-Instruct",
        "Polygl0t_Tucano3-1.5B-Instruct",
        "Polygl0t_Tucano3-4B-Instruct",
        "Polygl0t_Tucano3-4B-Think",
        // Qwen3 com especialistas (na RAM)
        "Qwen_Qwen3-30B-A3B",
        // S5-nano (Maritaca): Qwen3.5 4B por dentro, com MTP e torre de visão no checkpoint (ignoradas)
        "maritaca-ai_S5-nano",
        // Manacá 1B (LNCC): Llama com bias na atenção e na MLP
        "AIInstituteLNCC_manaca-1b-instruct",
        // LFM3-VL: o texto é o LFM3 (a torre de visão ainda não é lida)
        "LiquidAI_LFM3-VL-2B",
        // MLX "affine" (desempacotado na carga): 8 bits, 4 bits e o Bonsai ternário de 2 bits com Hadamard
        "LiquidAI_LFM3-VL-2B-MLX-8bit",
        "mlx-community_Qwen3.5-4B-4bit",
        "prism-ml_Ternary-Bonsai-2-4B-mlx-2bit",
    ] {
        if let Err(e) = conferir(&ler(nome)) {
            panic!("{nome} deveria rodar: {e}");
        }
    }
}

#[test]
fn nao_rodam_e_dizem_por_que() {
    for (nome, motivo) in [
        ("google_gemma-4-26B-A4B-it", "MoE"),
        ("google_gemma-4-31B-it", "k=v"),
        ("google_gemma-4-12B-it", "arquitetura 'gemma4_unified' não suportada"),
        ("Qwen_Qwen3.5-35B-A3B", "arquitetura 'qwen3_5_moe' não suportada"),
        ("Qwen_Qwen3.5-27B-FP8", "pesos já quantizados (fp8)"),
        ("LiquidAI_LFM3-1.7B-FP8", "pesos já quantizados"),
        ("ibm-granite_granite-4.0-h-1b", "camadas Mamba"),
        ("mistralai_Ministral-3-3B-Instruct-2512", "pesos já quantizados"),
        ("nvidia_NVIDIA-Nemotron-3-Nano-4B-BF16", "arquitetura 'nemotron_h' não suportada"),
        ("Amazon-FMR_Ergo-bf16", "arquitetura 'ergo' não suportada"),
        ("Polygl0t_Tucano3-4B-Instruct-FP8", "pesos já quantizados"),
        ("Polygl0t_Tucano3-35B-A3B-Instruct", "arquitetura 'qwen3_5_moe_text' não suportada"),
    ] {
        match conferir(&ler(nome)) {
            Ok(()) => panic!("{nome} não deveria rodar"),
            Err(e) => assert!(e.to_string().contains(motivo), "{nome}: esperava '{motivo}' no motivo, veio '{e}'"),
        }
    }
}

/// Todo peso com todo cache, nos modelos suportados: aceito, ou recusado aqui (antes dos pesos) dizendo por quê.
#[test]
fn formatos_de_peso_e_de_cache() {
    use motor::formatos::{bytes_cache, conferir as formatos, q6_ligado};
    use motor::{FormatoCache, Precisao};
    for nome in ["google_gemma-4-E2B-it", "Qwen_Qwen3.5-4B", "LiquidAI_LFM3-1.7B", "LiquidAI_LFM3-VL-2B", "unsloth_Llama-3.2-1B-Instruct", "ibm-granite_granite-4.0-1b", "Qwen_Qwen3-30B-A3B"] {
        let cfg = ler(nome);
        for p in [Precisao::Original, Precisao::Q8, Precisao::Q6] {
            for c in FormatoCache::TODOS {
                let q6 = p == Precisao::Q6 || c == FormatoCache::Q6;
                match formatos(&cfg, p, c) {
                    Ok(()) => assert!(!q6 || q6_ligado()),
                    Err(e) => assert!(q6 && !q6_ligado() && e.to_string().contains("experimental"), "{nome} {p:?}/{c:?}: {e}"),
                }
            }
        }
        // a conta é proporcional às posições e ao formato
        let f32_ = bytes_cache(&cfg, FormatoCache::F32, 64).unwrap();
        assert!(f32_ > 0 && bytes_cache(&cfg, FormatoCache::F32, 128).unwrap() == 2 * f32_);
        assert_eq!(bytes_cache(&cfg, FormatoCache::Bf16, 64).unwrap() * 2, f32_);
        assert_eq!(bytes_cache(&cfg, FormatoCache::Q8, 64).unwrap() * 128, f32_ * 34);
        assert_eq!(bytes_cache(&cfg, FormatoCache::Q6, 64).unwrap() * 128, f32_ * 26);
    }

    // cabeça de largura 48: os blocos de 32 não casam com ela
    let mut cfg = ler("Qwen_Qwen3-0.6B");
    cfg["head_dim"] = 48.into();
    assert!(formatos(&cfg, Precisao::Q8, FormatoCache::Bf16).is_ok());
    let e = formatos(&cfg, Precisao::Q8, FormatoCache::Q8).unwrap_err().to_string();
    assert!(e.contains("múltipla de 32") && e.contains("48"), "{e}");
}

#[test]
fn quanto_do_modelo_e_especialista() {
    use motor::arquiteturas::llama::pesos_dos_especialistas;
    // 48 camadas × 128 especialistas × 3 matrizes de 2048 × 768: 29 dos 30,5 bilhões de pesos
    assert_eq!(pesos_dos_especialistas(&ler("Qwen_Qwen3-30B-A3B")), 28_991_029_248);
    assert_eq!(pesos_dos_especialistas(&ler("Qwen_Qwen3-8B")), 0);
}

#[test]
fn pesos_fora_de_bf16_e_config_incompleto() {
    let mut cfg = ler("Qwen_Qwen3.5-2B");
    cfg["text_config"]["dtype"] = "float16".into();
    assert!(conferir(&cfg).unwrap_err().to_string().contains("float16"));

    let mut cfg = ler("Qwen_Qwen3.5-2B");
    cfg["text_config"]["linear_num_value_heads"] = 24.into(); // 24 para 16: não é múltiplo
    assert!(conferir(&cfg).unwrap_err().to_string().contains("não é múltiplo"));

    assert!(conferir(&serde_json::json!({})).unwrap_err().to_string().contains("model_type"));
    // MLX de 3 bits ou em outro modo: recusado dizendo por quê
    let mut cfg = ler("mlx-community_Qwen3.5-4B-4bit");
    cfg["quantization"]["bits"] = 3.into();
    assert!(conferir(&cfg).unwrap_err().to_string().contains("3 bits"));
    cfg["quantization"] = serde_json::json!({ "bits": 4, "group_size": 32, "mode": "mxfp4" });
    assert!(conferir(&cfg).unwrap_err().to_string().contains("mxfp4"));

    let sem_campos = serde_json::json!({ "model_type": "qwen3_5", "text_config": { "hidden_size": 8 } });
    assert!(conferir(&sem_campos).unwrap_err().to_string().contains("fora do esperado"));
}
