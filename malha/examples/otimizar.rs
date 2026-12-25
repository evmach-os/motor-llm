//! `cargo run --release -p malha --example otimizar -- modelo.glb saida.glb perto|normal|longe 99.5`
use malha::Uso;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let uso = match a[3].as_str() {
        "perto" => Uso::Perto,
        "longe" => Uso::Longe,
        _ => Uso::Normal,
    };
    let t = std::time::Instant::now();
    let b = std::fs::read(&a[1]).unwrap();
    let mut antes = String::new();
    let r = malha::otimizar(&b, uso, a[4].parse::<f32>().unwrap() / 100.0, &mut |p, e| {
        if e != antes {
            println!("{:>5.1}s {:>3.0}% {e}", t.elapsed().as_secs_f32(), p * 100.0);
            antes = e.into();
        }
    }, &|| false).unwrap();
    std::fs::write(&a[2], &r.glb).unwrap();
    println!("{:?} → {:?}\n{:?} alcançou {} · {} KB → {} KB · {:?}", r.antes, r.depois, r.nota, r.alcancou, b.len() / 1024, r.glb.len() / 1024, t.elapsed());
}
