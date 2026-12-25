//! Tempo da torre de visão por orçamento de tokens (imagem de teste de `referencia-imagem/`).
//!   MOTOR_MODELO=<pasta> cargo run --release -p motor --example visao_tempo [-- gpu:0]
fn main() -> anyhow::Result<()> {
    let pasta = motor::pasta_modelo();
    let disp = std::env::args().nth(1).unwrap_or_else(|| "gpu:0".into());
    let m = motor::carregar_com(&pasta, motor::Precisao::Q8)?;
    let (_, calc) = motor::dispositivo(Some(&disp))?;
    let img = image::open(pasta.join("referencia-imagem/imagem.png"))?.to_rgb8();
    let v = m.visao().expect("torre de visão");
    for orc in [70usize, 140, 280, 560] {
        let _ = v.codificar(calc.as_ref(), img.as_raw(), img.width() as usize, img.height() as usize, orc)?; // aquece
        let t = std::time::Instant::now();
        let s = v.codificar(calc.as_ref(), img.as_raw(), img.width() as usize, img.height() as usize, orc)?;
        println!("{orc:>5} tokens ({} soft): {:.0} ms", s.len() / m.hidden(), t.elapsed().as_secs_f64() * 1000.0);
    }
    Ok(())
}
