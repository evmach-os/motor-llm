//! Gemma 4 inteiro na GPU nativa × CPU, passo a passo: prompt de 600 tokens (dois blocos do prefill em lote, o
//! KV cresce de 256 para 1024 e o grafo do decode é regravado), 20 tokens de decode, e o corte do KV
//! (reaproveitar o prefixo) dando o mesmo resultado de recomeçar.
//!
//! Modelo: `MOTOR_MODELO` (padrão `../portable/dados/modelos/gemma-4-E2B-it`). Sem placa ou sem modelo, pula.

#[path = "comum/pular.rs"]
mod pular;

use motor::comum::{Calculo, Cpu};
use std::path::PathBuf;
use std::sync::Mutex;

/// Um teste de cada vez: cada um carrega o Gemma inteiro (vários GB de RAM no pico da carga), e o cargo roda os
/// testes de um arquivo em paralelo — dois ao mesmo tempo esgotavam a memória da máquina.
static UM_DE_CADA_VEZ: Mutex<()> = Mutex::new(());

fn erro_rel(a: &[f32], b: &[f32]) -> f32 {
    let d: f32 = a.iter().zip(b).map(|(x, y)| (x - y) * (x - y)).sum::<f32>().sqrt();
    d / b.iter().map(|y| y * y).sum::<f32>().sqrt().max(1e-12)
}

fn gemma_na_gpu_igual_a_cpu_passo_a_passo() {
    let _vez = UM_DE_CADA_VEZ.lock().unwrap_or_else(|e| e.into_inner());
    let pasta = pasta();
    let m = motor::carregar(&pasta).unwrap();
    let tok = motor::tokenizador(&pasta).unwrap();
    let base = tok.encode(motor::prompt_chat(&pasta, "Conte a história do Brasil desde 1500, com detalhes.").unwrap().as_str(), false).unwrap().get_ids().to_vec();
    let mut ids = base.clone();
    while ids.len() < 600 {
        ids.extend_from_slice(&base[1..]);
    }
    ids.truncate(600);
    let (_, g) = motor::dispositivo(Some("gpu:0")).unwrap();
    let g: &dyn Calculo = g.as_ref();

    let (mut eg, mut ec) = (m.novo_estado(), m.novo_estado());
    let mut lg = m.forward(g, &ids, &mut eg, None);
    let mut lc = m.forward(&Cpu, &ids, &mut ec, None);
    let mut pior = erro_rel(&lg, &lc);
    println!("prefill 600: erro {pior:.2e}");
    assert_eq!(motor::ops::argmax(&lg), motor::ops::argmax(&lc), "prefill: mesmo token");
    for passo in 0..20 {
        let id = motor::ops::argmax(&lc) as u32;
        lg = m.forward(g, &[id], &mut eg, None);
        lc = m.forward(&Cpu, &[id], &mut ec, None);
        let e = erro_rel(&lg, &lc);
        pior = pior.max(e);
        assert_eq!(motor::ops::argmax(&lg), motor::ops::argmax(&lc), "decode passo {passo}: mesmo token (erro {e:.2e})");
    }
    println!("pior erro dos logits em 21 passos: {pior:.2e}");
    assert!(pior < 1e-4, "logits GPU × CPU: {pior:.2e}");

    // corte do KV: volta para 300 posições e reprocessa o resto = o mesmo que já tinha
    let mut e2 = m.novo_estado();
    let completo = m.forward(g, &ids, &mut e2, None);
    assert!(e2.truncar(300), "o KV do Gemma na placa é cortável");
    let refeito = m.forward(g, &ids[300..], &mut e2, None);
    let e = erro_rel(&refeito, &completo);
    println!("corte do KV: erro {e:.2e}");
    assert!(e < 1e-5, "reaproveitar o prefixo muda o resultado: {e:.2e}");
}

/// O cache compacto na placa × na CPU, nos quatro formatos e com os pesos em Q6: os mesmos tokens, os bytes certos e o
/// corte do KV igual a recomeçar.
fn cache_compacto_na_placa_igual_a_cpu() {
    let _vez = UM_DE_CADA_VEZ.lock().unwrap_or_else(|e| e.into_inner());
    let m = motor::carregar_com(&pasta(), motor::Precisao::Q6).unwrap();
    let (_, g) = motor::dispositivo(Some("gpu:0")).unwrap();
    let g: &dyn Calculo = g.as_ref();
    let ids: Vec<u32> = (0..300).map(|i| 1000 + (i * 7919 % 20000) as u32).collect();
    let mut bytes = Vec::new();
    for f in motor::FormatoCache::TODOS {
        let (mut eg, mut ec) = (m.novo_estado_com(f), m.novo_estado_com(f));
        let completo = m.forward(g, &ids, &mut eg, None);
        let (mut lg, mut lc) = (completo.clone(), m.forward(&Cpu, &ids, &mut ec, None));
        let mut pior = erro_rel(&lg, &lc);
        for _ in 0..6 {
            let id = motor::ops::argmax(&lc) as u32;
            lg = m.forward(g, &[id], &mut eg, None);
            lc = m.forward(&Cpu, &[id], &mut ec, None);
            pior = pior.max(erro_rel(&lg, &lc));
        }
        println!("{f:?}: pior erro {pior:.2e} · {} bytes na placa", eg.bytes());
        // um valor na divisa entre dois inteiros pode cair em lados diferentes na placa e na CPU
        assert!(pior < if f == motor::FormatoCache::F32 { 1e-4 } else { 2e-2 }, "{f:?}: {pior:.2e}");
        bytes.push(eg.bytes() as u64);
        assert!(eg.truncar(150));
        let e = erro_rel(&m.forward(g, &ids[150..], &mut eg, None), &completo);
        assert!(e < 1e-2, "{f:?}: reaproveitar o prefixo muda o resultado: {e:.2e}");
    }
    // a mesma capacidade nos quatro: a proporção é a dos formatos
    for (b, f) in bytes.iter().zip(motor::FormatoCache::TODOS) {
        assert_eq!(*b, f.bytes(bytes[0] / 4), "{f:?}");
    }
}

/// D7: o decode guloso pela placa (argmax na GPU, desce só o id) dá os mesmos tokens que baixar os logits e
/// fazer o argmax na CPU — 48 passos depois de um prompt de 300 tokens.
fn argmax_na_placa_igual_ao_da_cpu() {
    let _vez = UM_DE_CADA_VEZ.lock().unwrap_or_else(|e| e.into_inner());
    let pasta = pasta();
    let modelo = motor::carregar(&pasta).unwrap();
    let (_, gpu) = motor::dispositivo(Some("gpu:0")).unwrap();
    let prompt: Vec<u32> = (0..300).map(|i| 1000 + (i * 7919 % 20000) as u32).collect();
    let (mut a, mut b) = (modelo.novo_estado(), modelo.novo_estado());
    let la = modelo.forward(gpu.as_ref(), &prompt, &mut a, None);
    let lb = modelo.forward(gpu.as_ref(), &prompt, &mut b, None);
    let (mut ia, mut ib) = (motor::ops::argmax(&la) as u32, motor::ops::argmax(&lb) as u32);
    let (mut seq_a, mut seq_b) = (vec![ia], vec![ib]);
    let t = std::time::Instant::now();
    for _ in 0..48 {
        ia = motor::ops::argmax(&modelo.forward(gpu.as_ref(), &[ia], &mut a, None)) as u32;
        seq_a.push(ia);
    }
    let d_cpu = t.elapsed();
    let t = std::time::Instant::now();
    for _ in 0..48 {
        ib = modelo.proximo_guloso(gpu.as_ref(), ib, &mut b).expect("o Gemma na placa tem o caminho guloso");
        seq_b.push(ib);
    }
    let d_gpu = t.elapsed();
    println!("48 passos: logits na RAM + argmax na CPU {:.2} ms/token · argmax na placa {:.2} ms/token", d_cpu.as_secs_f64() * 1000.0 / 48.0, d_gpu.as_secs_f64() * 1000.0 / 48.0);
    assert_eq!(seq_a, seq_b, "o argmax da placa escolhe os mesmos tokens");
    assert_eq!(a.posicao, b.posicao);
}

fn pasta() -> PathBuf {
    std::env::var("MOTOR_MODELO")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../portable/dados/modelos/gemma-4-E2B-it"))
}

fn falta() -> Option<String> {
    pular::falta_placa().or_else(|| pular::falta_modelo(&pasta()))
}

fn main() -> std::process::ExitCode {
    pular::rodar(vec![
        pular::teste("gemma_na_gpu_igual_a_cpu_passo_a_passo", falta, gemma_na_gpu_igual_a_cpu_passo_a_passo),
        pular::teste("cache_compacto_na_placa_igual_a_cpu", falta, cache_compacto_na_placa_igual_a_cpu),
        pular::teste("argmax_na_placa_igual_ao_da_cpu", falta, argmax_na_placa_igual_ao_da_cpu),
    ])
}
