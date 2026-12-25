//! TripoSR nativo pela linha de comando, para medir e para conferir com o PyTorch (`ferramentas/referencia-triposr.py`):
//! `cargo run --release -p motor --example triposr -- model.ckpt entrada.png saida.glb [cpu|0|1] [faces] [pasta dos valores]`
use std::io::Write;

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    anyhow::ensure!(a.len() >= 3, "uso: triposr model.ckpt entrada.png saida.glb [cpu|N] [faces, 0 = todas] [pasta]");
    let img = image::open(&a[1])?.to_rgba8();
    let img = motor::triposr::Imagem { larg: img.width() as usize, alt: img.height() as usize, rgba: img.into_raw() };
    let placa = a.get(3).and_then(|p| p.parse().ok());
    let faces = a.get(4).and_then(|f| f.parse().ok()).filter(|&f| f > 0);
    let t = std::time::Instant::now();
    let mut valores = a.get(5).map(|p| {
        let p = std::path::PathBuf::from(p);
        move |nome: &str, v: &[f32]| {
            let mut f = std::io::BufWriter::new(std::fs::File::create(p.join(format!("{nome}.f32"))).expect("pasta dos valores"));
            v.iter().for_each(|v| f.write_all(&v.to_le_bytes()).expect("gravar"));
        }
    });
    let mut etapa = String::new();
    let mut andar = |e: &str, _: f32| {
        if e != etapa {
            eprintln!("{:6.2} s  {e}", t.elapsed().as_secs_f32());
            etapa = e.into();
        }
        true
    };
    let olhar = valores.as_mut().map(|v| v as &mut dyn FnMut(&str, &[f32]));
    let m = motor::triposr::gerar(a[0].as_ref(), &img, placa, 256, faces, &mut andar, olhar)?;
    std::fs::write(&a[2], m.glb("teste"))?;
    eprintln!("{:6.2} s  pronto: {} pontos, {} triângulos, volume {:.5}", t.elapsed().as_secs_f32(), m.pontos.len(), m.faces.len(), m.volume());
    Ok(())
}
