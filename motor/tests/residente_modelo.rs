//! O forward residente (GPU, grafo CUDA) contra a CPU, passo a passo, com o modelo de `MOTOR_MODELO`:
//! prefill de ~250 tokens e decode passando de 256 posições — o KV cache da placa cresce e o grafo é
//! gravado de novo no meio. Compara os logits de cada passo (erro relativo) e o token mais provável.
//! Só roda com `MOTOR_DISPOSITIVO=gpu` e um modelo cujo forward residente exista (hoje: Gemma 4).

use motor::comum::Cpu;
use motor::gpu::Gpu;
use motor::{carregar, ops, pasta_modelo, tokenizador};

fn erro_rel(a: &[f32], b: &[f32]) -> f32 {
    let d: f32 = a.iter().zip(b).map(|(x, y)| (x - y) * (x - y)).sum::<f32>().sqrt();
    d / b.iter().map(|y| y * y).sum::<f32>().sqrt().max(1e-12)
}

#[test]
fn residente_igual_a_cpu_passo_a_passo() {
    if std::env::var("MOTOR_DISPOSITIVO").as_deref() != Ok("gpu") {
        println!("MOTOR_DISPOSITIVO != gpu — teste da GPU pulado");
        return;
    }
    let pasta = pasta_modelo();
    let m = carregar(&pasta).unwrap();
    if !m.descricao().starts_with("gemma4") {
        println!("{}: sem forward residente — pulado", m.descricao());
        return;
    }
    let tok = tokenizador(&pasta).unwrap();
    let frase = "O motor roda o modelo inteiro na placa, camada por camada, sem voltar para a CPU. ";
    let mut ids: Vec<u32> = tok.encode(frase.repeat(14).as_str(), true).unwrap().get_ids().to_vec();
    ids.truncate(250);
    let gpu = Gpu::novo().unwrap();

    let (mut eg, mut ec) = (m.novo_estado(), m.novo_estado());
    let mut lg = m.forward(&gpu, &ids, &mut eg, None);
    let mut lc = m.forward(&Cpu, &ids, &mut ec, None);
    assert!(eg.gpu.is_some(), "o forward na GPU não usou o caminho residente");
    let mut pior = 0.0f32;
    for passo in 0..16 {
        let e = erro_rel(&lg, &lc);
        let (ag, ac) = (ops::argmax(&lg), ops::argmax(&lc));
        println!("posição {:>3}: erro relativo dos logits {e:.2e} · top-1 gpu {ag} cpu {ac}", eg.posicao);
        pior = pior.max(e);
        assert!(e < 1e-4, "passo {passo}: logits divergem ({e:.2e})");
        assert_eq!(ag, ac, "passo {passo}: token mais provável diferente");
        // os dois seguem o MESMO token (o da CPU), para comparar sempre a mesma conta
        let prox = ac as u32;
        lg = m.forward(&gpu, &[prox], &mut eg, None);
        lc = m.forward(&Cpu, &[prox], &mut ec, None);
    }
    assert!(eg.posicao > 256, "o teste deveria passar de 256 posições (crescer o KV cache)");
    println!("pior erro relativo {pior:.2e} em {} posições · memória de geração na placa: {:.1} MB", eg.posicao, eg.bytes() as f64 / 1e6);
}
