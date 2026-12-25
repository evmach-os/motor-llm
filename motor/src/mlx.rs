//! Pesos no formato do MLX (Apple): quantização "affine" e a rotação de Hadamard do Bonsai (PrismML).
//!
//! **Affine** (`config.json` → `"quantization": {"bits", "group_size", "mode": "affine"}`): cada linear (e o
//! embedding) vem como `<nome>.weight` em `uint32` — `32/bits` valores por palavra, o primeiro nos bits baixos,
//! ao longo da entrada —, `<nome>.scales` e `<nome>.biases` (um por grupo de `group_size` entradas). O valor é
//! `w = escala · q + bias` (`mx.dequantize`). O `config.json` pode trocar bits/grupo por módulo
//! (`"quantization": {…, "<módulo>": {"bits": 8, "group_size": 64}}`).
//!
//! **Hadamard** (Bonsai, `hadamard.json`): o runtime deles multiplica a ENTRADA de cada linear marcada por
//! `H·diag(sinais)` (Hadamard de Sylvester normalizada, em blocos de `block_size` da entrada) e o embedding sai
//! por `diag(sinais)·H`. As duas coisas são a mesma conta sobre cada LINHA da matriz guardada:
//! `linha' = sinais ⊙ H(linha)` — então a rotação é desfeita na carga e o resto do motor vê um Qwen3.5 comum.
//!
//! A [`crate::pesos::Pesos`] usa este módulo para entregar esses tensores já desempacotados: as arquiteturas
//! não sabem que o checkpoint era MLX.

use anyhow::{Result, bail};
use serde_json::Value;
use std::collections::HashMap;

/// Bits e grupo de uma matriz quantizada.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quant {
    pub bits: u32,
    pub grupo: usize,
}

/// A quantização do `config.json`: a padrão e as trocas por módulo (`None` = módulo não quantizado).
#[derive(Clone, Debug)]
pub struct ConfigMlx {
    pub padrao: Quant,
    por_modulo: HashMap<String, Option<Quant>>,
}

/// Os bits que o motor desempacota: os que dividem a palavra de 32 bits.
const BITS: [u32; 3] = [2, 4, 8];

fn quant_de(v: &Value) -> Result<Quant> {
    let bits = v["bits"].as_u64().unwrap_or(0) as u32;
    let grupo = v["group_size"].as_u64().unwrap_or(0) as usize;
    if !BITS.contains(&bits) {
        bail!("MLX de {bits} bits: o motor lê 2, 4 ou 8");
    }
    if grupo == 0 || !grupo.is_multiple_of((32 / bits) as usize) {
        bail!("MLX com grupo de {grupo}: não implementado");
    }
    Ok(Quant { bits, grupo })
}

impl ConfigMlx {
    /// Lê `quantization` (ou o `quantization_config` que o mlx-lm escreve igual, sem `quant_method`).
    /// `Ok(None)` = o modelo não é MLX quantizado.
    pub fn ler(cfg: &Value) -> Result<Option<Self>> {
        let q = match (cfg.get("quantization").filter(|q| q.is_object()), cfg.get("quantization_config").filter(|q| q.is_object())) {
            (Some(q), _) => q,
            (None, Some(q)) if q.get("quant_method").is_none() && q.get("bits").is_some() => q,
            _ => return Ok(None),
        };
        match q["mode"].as_str().unwrap_or("affine") {
            "affine" => {}
            outro => bail!("MLX no modo '{outro}': o motor lê só o 'affine'"),
        }
        let padrao = quant_de(q)?;
        let mut por_modulo = HashMap::new();
        for (k, v) in q.as_object().into_iter().flatten() {
            match v {
                Value::Object(_) => {
                    por_modulo.insert(k.clone(), Some(quant_de(v)?));
                }
                Value::Bool(false) => {
                    por_modulo.insert(k.clone(), None);
                }
                _ => {}
            }
        }
        Ok(Some(Self { padrao, por_modulo }))
    }

    /// A quantização do módulo (o nome do tensor sem o `.weight`).
    pub fn de(&self, modulo: &str) -> Option<Quant> {
        match self.por_modulo.get(modulo) {
            Some(q) => *q,
            None => Some(self.padrao),
        }
    }
}

/// `mx.dequantize` (affine): `palavras` `[linhas, entrada·bits/32]`, `escalas` e `bias` `[linhas, entrada/grupo]`
/// → `[linhas, entrada]` em f32 (a conta em f32, como o `quantized_matmul` do MLX acumula).
pub fn desquantizar(palavras: &[u32], escalas: &[f32], bias: &[f32], linhas: usize, q: Quant) -> Result<Vec<f32>> {
    let por_palavra = (32 / q.bits) as usize;
    if linhas == 0 || !palavras.len().is_multiple_of(linhas) {
        bail!("MLX: {} palavras para {linhas} linhas", palavras.len());
    }
    let entrada = palavras.len() / linhas * por_palavra;
    let grupos = entrada / q.grupo;
    if !entrada.is_multiple_of(q.grupo) || escalas.len() != linhas * grupos || bias.len() != linhas * grupos {
        bail!("MLX: escalas/bias com {} valores para {linhas} × {grupos} grupos (entrada {entrada}, grupo {})", escalas.len(), q.grupo);
    }
    let mascara = (1u32 << q.bits) - 1;
    let mut saida = vec![0.0f32; linhas * entrada];
    use rayon::prelude::*;
    saida.par_chunks_mut(entrada).enumerate().for_each(|(r, linha)| {
        let ws = &palavras[r * entrada / por_palavra..(r + 1) * entrada / por_palavra];
        for (c, v) in linha.iter_mut().enumerate() {
            let qv = (ws[c / por_palavra] >> ((c % por_palavra) as u32 * q.bits)) & mascara;
            let g = r * grupos + c / q.grupo;
            *v = escalas[g] * qv as f32 + bias[g];
        }
    });
    Ok(saida)
}

/// Hadamard de Sylvester normalizada (1/√bloco) em cada bloco de `bloco` valores — a `mx.hadamard_transform`.
pub fn hadamard_em_blocos(x: &mut [f32], bloco: usize) {
    // a escala em f64 e depois f32 (o mesmo número que o numpy e o MLX usam)
    let escala = (1.0 / (bloco as f64).sqrt()) as f32;
    for b in x.chunks_mut(bloco) {
        let mut h = 1;
        while h < b.len() {
            for i in (0..b.len()).step_by(2 * h) {
                for j in i..i + h {
                    let (a, c) = (b[j], b[j + h]);
                    b[j] = a + c;
                    b[j + h] = a - c;
                }
            }
            h *= 2;
        }
        b.iter_mut().for_each(|v| *v *= escala);
    }
}

/// Desfaz a rotação do Bonsai nas linhas de `w` (`[linhas, entrada]`): `linha' = sinais ⊙ H(linha)`.
pub fn desfazer_rotacao(w: &mut [f32], sinais: &[f32], bloco: usize) -> Result<()> {
    let entrada = sinais.len();
    if bloco == 0 || !bloco.is_power_of_two() || !entrada.is_multiple_of(bloco) || !w.len().is_multiple_of(entrada) {
        bail!("Hadamard: bloco {bloco} não serve para a entrada {entrada}");
    }
    if sinais.iter().any(|s| *s != 1.0 && *s != -1.0) {
        bail!("Hadamard: sinais fora de ±1");
    }
    use rayon::prelude::*;
    w.par_chunks_mut(entrada).for_each(|linha| {
        hadamard_em_blocos(linha, bloco);
        linha.iter_mut().zip(sinais).for_each(|(v, s)| *v *= s);
    });
    Ok(())
}

/// Os nomes do mlx-vlm → os do transformers (o que as arquiteturas do motor pedem): `language_model.model.*` é
/// o `model.language_model.*` do transformers 5, e a torre de visão e o projetor perdem o `model.`.
pub fn nome_mlx(nome: &str) -> Option<String> {
    const TROCAS: [(&str, &str); 4] = [
        ("model.language_model.", "language_model.model."),
        ("model.vision_tower.", "vision_tower."),
        ("model.multi_modal_projector.", "multi_modal_projector."),
        ("lm_head.", "language_model.lm_head."),
    ];
    TROCAS.iter().find_map(|(hf, mlx)| nome.strip_prefix(hf).map(|r| format!("{mlx}{r}")))
}

#[cfg(test)]
mod testes {
    use super::*;
    use serde_json::json;

    /// Empacota à mão como o `mx.quantize`: o primeiro valor nos bits baixos da palavra.
    fn empacotar(qs: &[u32], bits: u32) -> Vec<u32> {
        let por = (32 / bits) as usize;
        qs.chunks(por).map(|c| c.iter().enumerate().fold(0u32, |w, (i, q)| w | (q << (i as u32 * bits)))).collect()
    }

    #[test]
    fn desquantiza_2_4_e_8_bits() {
        for bits in [2u32, 4, 8] {
            let (linhas, entrada, grupo) = (2usize, 64usize, 32usize);
            let maximo = (1u32 << bits) - 1;
            let qs: Vec<u32> = (0..linhas * entrada).map(|i| (i as u32 * 7 + 3) % (maximo + 1)).collect();
            let escalas = [0.5f32, -0.25, 2.0, 0.125];
            let bias = [1.0f32, 0.0, -3.0, 0.5];
            let w = desquantizar(&empacotar(&qs, bits), &escalas, &bias, linhas, Quant { bits, grupo }).unwrap();
            assert_eq!(w.len(), linhas * entrada);
            for (i, v) in w.iter().enumerate() {
                let g = (i / entrada) * (entrada / grupo) + (i % entrada) / grupo;
                assert_eq!(*v, escalas[g] * qs[i] as f32 + bias[g], "{bits} bits, posição {i}");
            }
        }
        // escalas que não fecham com a forma: erro, não pânico
        assert!(desquantizar(&[0; 4], &[1.0], &[0.0], 2, Quant { bits: 8, grupo: 4 }).is_err());
    }

    #[test]
    fn config_padrao_por_modulo_e_recusas() {
        let c = ConfigMlx::ler(&json!({ "quantization": { "bits": 4, "group_size": 64, "lm_head": { "bits": 8, "group_size": 32 }, "x": false } }))
            .unwrap()
            .unwrap();
        assert_eq!(c.de("model.layers.0.mlp.up_proj"), Some(Quant { bits: 4, grupo: 64 }));
        assert_eq!(c.de("lm_head"), Some(Quant { bits: 8, grupo: 32 }));
        assert_eq!(c.de("x"), None);
        assert!(ConfigMlx::ler(&json!({ "quantization_config": { "quant_method": "fp8" } })).unwrap().is_none());
        assert!(ConfigMlx::ler(&json!({ "quantization_config": { "bits": 8, "group_size": 64 } })).unwrap().is_some());
        assert!(ConfigMlx::ler(&json!({ "quantization": { "bits": 3, "group_size": 64 } })).unwrap_err().to_string().contains("3 bits"));
        assert!(ConfigMlx::ler(&json!({ "quantization": { "bits": 4, "group_size": 32, "mode": "mxfp4" } })).unwrap_err().to_string().contains("mxfp4"));
    }

    #[test]
    fn hadamard_e_a_inversa_dela_mesma() {
        // H normalizada de Sylvester é simétrica e ortogonal: aplicar duas vezes devolve o vetor
        let original: Vec<f32> = (0..16).map(|i| (i as f32 * 0.37).sin()).collect();
        let mut x = original.clone();
        hadamard_em_blocos(&mut x, 8);
        // H₂ ⊗ … : o primeiro valor de cada bloco é a soma ÷ √8
        let soma: f32 = original[..8].iter().sum();
        assert!((x[0] - soma / 8f32.sqrt()).abs() < 1e-6);
        hadamard_em_blocos(&mut x, 8);
        for (a, b) in x.iter().zip(&original) {
            assert!((a - b).abs() < 1e-6);
        }
        // a rotação desfeita na linha é a mesma conta que o runtime faz na ativação: W'·x = W·H·(s ⊙ x)
        let w: Vec<f32> = (0..32).map(|i| ((i * 5 % 11) as f32) - 5.0).collect(); // 2 linhas × 16
        let s: Vec<f32> = (0..16).map(|i| if i % 3 == 0 { -1.0 } else { 1.0 }).collect();
        let xin: Vec<f32> = (0..16).map(|i| (i as f32 * 0.21).cos()).collect();
        let mut hx: Vec<f32> = xin.iter().zip(&s).map(|(a, b)| a * b).collect();
        hadamard_em_blocos(&mut hx, 8);
        let mut w2 = w.clone();
        desfazer_rotacao(&mut w2, &s, 8).unwrap();
        for r in 0..2 {
            let runtime: f32 = w[r * 16..(r + 1) * 16].iter().zip(&hx).map(|(a, b)| a * b).sum();
            let motor: f32 = w2[r * 16..(r + 1) * 16].iter().zip(&xin).map(|(a, b)| a * b).sum();
            assert!((runtime - motor).abs() < 1e-4, "{runtime} × {motor}");
        }
    }

    #[test]
    fn nomes_do_mlx_vlm() {
        assert_eq!(nome_mlx("model.language_model.layers.0.mlp.up_proj.weight").unwrap(), "language_model.model.layers.0.mlp.up_proj.weight");
        assert_eq!(nome_mlx("model.vision_tower.patchifier.weight").unwrap(), "vision_tower.patchifier.weight");
        assert_eq!(nome_mlx("model.layers.0.x"), None);
    }
}
