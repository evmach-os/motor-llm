//! A VISÃO do Gemma 4 contra a implementação oficial (`ferramentas/referencia_imagem.py`):
//! 1. pré-processamento: o PNG de teste → patches iguais aos do processador oficial (bicúbico do Pillow);
//! 2. torre: os patches oficiais → os soft tokens oficiais (CPU e, havendo placa, GPU);
//! 3. modelo inteiro: o prompt com a imagem → os logits e a geração gulosa oficiais.
//!
//! Modelo: `MOTOR_MODELO` (padrão `../portable/dados/modelos/gemma-4-E2B-it`), com `referencia-imagem/`.

#[path = "comum/pular.rs"]
mod pular;

use motor::comum::{Calculo, Cpu, Entrada};
use motor::imagem::Patches;
use std::path::PathBuf;

fn pasta() -> PathBuf {
    std::env::var("MOTOR_MODELO").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../portable/dados/modelos/gemma-4-E2B-it"))
}

fn f32s(p: &std::path::Path) -> Vec<f32> {
    std::fs::read(p).unwrap().as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect()
}

fn erro_rel(a: &[f32], b: &[f32]) -> f32 {
    let d: f32 = a.iter().zip(b).map(|(x, y)| (x - y) * (x - y)).sum::<f32>().sqrt();
    d / b.iter().map(|y| y * y).sum::<f32>().sqrt().max(1e-12)
}

fn visao_igual_a_oficial() {
    let pasta = pasta();
    let refd = pasta.join("referencia-imagem");
    let entrada: serde_json::Value = serde_json::from_slice(&std::fs::read(refd.join("entrada.json")).unwrap()).unwrap();
    let pix_ref = f32s(&refd.join("pixels.f32"));
    let pos_ref: Vec<(i32, i32)> = std::fs::read(refd.join("posicoes.i32")).unwrap().as_chunks::<8>().0.iter().map(|b| (i32::from_le_bytes(b[..4].try_into().unwrap()), i32::from_le_bytes(b[4..].try_into().unwrap()))).collect();
    let visao_ref = f32s(&refd.join("visao.f32"));

    // 1) pré-processamento
    let img = image::open(refd.join("imagem.png")).unwrap().to_rgb8();
    let (w, h) = (img.width() as usize, img.height() as usize);
    let pt = motor::imagem::preparar(img.as_raw(), w, h, 16, 2520, 3).unwrap();
    assert_eq!(pt.posicoes, pos_ref, "posições dos patches");
    let max_dif = pt.valores.iter().zip(&pix_ref).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
    println!("pré-processamento: {} patches, maior diferença {max_dif:.2e} (1/255 = 3,9e-3)", pt.posicoes.len());
    assert!(max_dif < 1e-6, "o redimensionamento não bate com o do Pillow: {max_dif:.2e}");

    // 2) torre, com os patches oficiais
    // `MOTOR_PRECISAO=q8`: os pesos como o app usa (padrão: bf16, a conta do oficial)
    let precisao = if std::env::var("MOTOR_PRECISAO").is_ok_and(|p| p == "q8") { motor::Precisao::Q8 } else { motor::Precisao::Original };
    let modelo = motor::carregar_com(&pasta, precisao).unwrap();
    let visao = modelo.visao().expect("o checkpoint tem a torre de visão");
    // o tamanho de cada soft token é o hidden do TEXTO (1536 no E2B, 2560 no E4B)
    let hd = modelo.hidden();
    let pt_ref = Patches { valores: pix_ref, posicoes: pos_ref, largura: pt.largura, altura: pt.altura };
    let mut calcs: Vec<(String, Box<dyn Calculo + Send>)> = vec![("cpu".into(), Box::new(Cpu))];
    if !motor::placas().is_empty() {
        calcs.push(motor::dispositivo(Some("gpu:0")).unwrap());
    }
    for (nome, calc) in &calcs {
        let t = std::time::Instant::now();
        let v = visao.codificar_patches(calc.as_ref(), &pt_ref).unwrap();
        let e = erro_rel(&v, &visao_ref);
        println!("torre ({nome}): {} soft tokens em {:.2?} · erro {e:.2e}", v.len() / hd, t.elapsed());
        assert_eq!(v.len(), visao_ref.len());
        // em Q8 a torre também é quantizada: o erro é o da quantização (~1,5e-2), não da implementação
        let tolerancia = if precisao == motor::Precisao::Q8 { 5e-2 } else { 1e-4 };
        assert!(e < tolerancia, "torre ({nome}) × oficial: {e:.2e}");
    }

    // 3) modelo inteiro, na placa (ou na CPU sem placa): prompt com a imagem → logits e geração
    let (nome, calc) = calcs.pop().unwrap();
    let soft = visao.codificar(calc.as_ref(), img.as_raw(), w, h, 280).unwrap();
    let ids: Vec<u32> = entrada["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as u32).collect();
    let tk = visao.tokens();
    let mut k = 0;
    let entradas: Vec<Entrada> = ids
        .iter()
        .map(|&id| {
            if id == tk.imagem {
                k += 1;
                Entrada::Vetor(&soft[(k - 1) * hd..k * hd])
            } else {
                Entrada::Token(id)
            }
        })
        .collect();
    assert_eq!(k * hd, soft.len(), "um vetor por token de imagem");
    let mut est = modelo.novo_estado();
    let mut logits = modelo.forward_entradas(calc.as_ref(), &entradas, &mut est, None);
    let logits_ref = f32s(&refd.join("logits.f32"));
    let e = erro_rel(&logits, &logits_ref);
    let top = |l: &[f32]| {
        let mut i: Vec<usize> = (0..l.len()).collect();
        i.sort_by(|a, b| l[*b].total_cmp(&l[*a]));
        i.truncate(5);
        i
    };
    let top5_ref: Vec<usize> = entrada["top5"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as usize).collect();
    println!("logits ({nome}): erro {e:.2e} · top5 {:?} · oficial {top5_ref:?}", top(&logits));
    assert_eq!(top(&logits)[0], top5_ref[0], "token mais provável");
    let esperado: Vec<u32> = entrada["gerado_ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as u32).collect();
    let mut gerado = Vec::new();
    for _ in 0..esperado.len() {
        let id = motor::ops::argmax(&logits) as u32;
        gerado.push(id);
        logits = modelo.forward(calc.as_ref(), &[id], &mut est, None);
    }
    let tok = motor::tokenizador(&pasta).unwrap();
    println!("gerado: {:?}", tok.decode(&gerado, true).unwrap());
    if precisao == motor::Precisao::Q8 {
        // Q8: o texto pode divergir do oficial em algum ponto; o começo tem que ser o mesmo
        assert_eq!(gerado[..4], esperado[..4], "começo da geração gulosa com a imagem (Q8)");
    } else {
        assert_eq!(gerado, esperado, "geração gulosa com a imagem");
    }
}

fn falta() -> Option<String> {
    let entrada = pasta().join("referencia-imagem").join("entrada.json");
    pular::falta_modelo(&pasta()).or_else(|| pular::falta_arquivo(&entrada, "falta a referência: rode ferramentas/referencia_imagem.py"))
}

fn main() -> std::process::ExitCode {
    pular::rodar(vec![
        pular::teste("visao_igual_a_oficial", falta, visao_igual_a_oficial),
    ])
}
