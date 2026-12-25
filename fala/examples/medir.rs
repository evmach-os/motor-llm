//! Qualidade e tempo da transcrição: `cargo run --release -p fala --example medir -- <modelo.bin> <pasta> [threads]`.
//! A pasta tem `x.wav` (PCM 16 bits, 16 kHz, mono) e `x.txt` com o texto certo. Imprime cada trecho e o resumo
//! (WER: erros de palavra sobre o total de palavras).
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

fn palavras(s: &str) -> Vec<String> {
    s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|p| !p.is_empty()).map(String::from).collect()
}

/// Distância de edição em palavras.
fn erros(a: &[String], b: &[String]) -> usize {
    let mut linha: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut diagonal = linha[0];
        linha[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let novo = (diagonal + usize::from(x != y)).min(linha[j] + 1).min(linha[j + 1] + 1);
            diagonal = std::mem::replace(&mut linha[j + 1], novo);
        }
    }
    linha[b.len()]
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let threads = a.get(3).and_then(|t| t.parse().ok()).unwrap_or(4);
    let t0 = Instant::now();
    let mut m = fala::Modelo::abrir(Path::new(&a[1])).expect("modelo");
    println!("carga {:.0} ms, {threads} threads", t0.elapsed().as_secs_f64() * 1e3);
    let mut arquivos: Vec<_> = std::fs::read_dir(&a[2]).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e == "wav")).collect();
    arquivos.sort();
    let vocabulario = std::env::var("VOCABULARIO").unwrap_or_default();
    let (mut total, mut errados, mut exatos, mut tempos, mut segundos, mut fora) = (0, 0, 0, vec![], 0.0, 0);
    for f in &arquivos {
        let b = std::fs::read(f).unwrap();
        let dados = b.windows(4).position(|w| w == b"data").unwrap() + 8;
        let x: Vec<f32> = b[dados..].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0).collect();
        let certo = std::fs::read_to_string(f.with_extension("txt")).unwrap_or_default();
        let t = Instant::now();
        let r = m.transcrever(&x, "pt", &vocabulario, threads, &AtomicBool::new(false)).expect("transcrição");
        let ms = t.elapsed().as_secs_f64() * 1e3;
        let (p, q) = (palavras(&certo), palavras(&r.texto));
        let e = erros(&p, &q);
        let descarte = fala::motivo_para_descartar(&r);
        println!("{ms:5.0} ms  {:4.1} s  erros {e}/{}  conf {:.2} sem_fala {:.2} {descarte:?}  | {}  << {}", x.len() as f32 / 16e3, p.len(), r.confianca, r.sem_fala, r.texto, certo.trim());
        total += p.len();
        errados += e;
        exatos += usize::from(e == 0);
        fora += usize::from(descarte.is_some());
        tempos.push(ms);
        segundos += x.len() as f64 / 16e3;
    }
    tempos.sort_by(f64::total_cmp);
    let n = tempos.len();
    println!(
        "RESUMO {n} trechos, {segundos:.0} s de áudio: WER {:.1}%, exatos {exatos}/{n}, descartados {fora}; tempo mediano {:.0} ms, p95 {:.0} ms, {:.2}x o tempo do áudio",
        100.0 * errados as f64 / total.max(1) as f64,
        tempos[n / 2],
        tempos[(n * 95 / 100).min(n - 1)],
        tempos.iter().sum::<f64>() / 1e3 / segundos
    );
}
