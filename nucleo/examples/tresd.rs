//! Os modelos 3D locais de ponta a ponta, com os pesos de verdade (fora dos testes: são gigabytes).
//!
//!   cargo run --release -p nucleo --example tresd -- DADOS baixar MODELO
//!   cargo run --release -p nucleo --example tresd -- DADOS gerar MODELO imagem.png [malha.glb] [--faces N] [--sem-textura] [--cancelar SEGUNDOS]
//!   cargo run --release -p nucleo --example tresd -- DADOS remover MODELO
//!
//! `baixar` aceita a DINOv3 License em nome de quem o executa.

use nucleo::tresd::{LOCAL, Pedido3d, Tipo, Tresd};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn main() -> Result<(), String> {
    nucleo::preparar_processo();
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [dados, acao, modelo, resto @ ..] = a.as_slice() else { return Err("uso: DADOS baixar|gerar|remover MODELO …".into()) };
    let dados = std::path::Path::new(dados);
    let t = Tresd::abrir(
        dados,
        Arc::new(nucleo::online::Online::abrir(dados)),
        Arc::new(nucleo::registro::Registro::novo(dados.to_path_buf())),
        Arc::new(nucleo::desempenho::Desempenho::novo(dados.join("desempenho"))),
    );
    let t0 = Instant::now();
    let ver = || t.modelos_locais().into_iter().find(|m| m["id"] == *modelo).ok_or("modelo desconhecido");
    match acao.as_str() {
        "baixar" => {
            t.baixar_modelo(modelo, true)?;
            let mut ultima = String::new();
            loop {
                let m = ver()?;
                let etapa = m["etapa"].as_str().unwrap_or_default().to_string();
                if etapa != ultima {
                    println!("{:7.1} s  {etapa} ({} de {})", t0.elapsed().as_secs_f64(), m["feitos"], m["total"]);
                    ultima = etapa;
                }
                if m["baixando"] == false {
                    println!("{:7.1} s  baixado: {} {}", t0.elapsed().as_secs_f64(), m["baixado"], m["erro"]);
                    return Ok(());
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        "remover" => {
            println!("{}", ver()?["remover"]);
            t.remover_modelo(modelo)
        }
        "gerar" => {
            let valor = |n: &str| resto.iter().position(|x| x == n).and_then(|i| resto.get(i + 1)).and_then(|x| x.parse::<u32>().ok());
            let ler = |p: &String| std::fs::read(p).map_err(|e| format!("{p}: {e}"));
            let imagem = ler(resto.first().ok_or("falta a imagem")?)?;
            let malha = resto.get(1).filter(|p| p.ends_with(".glb")).map(ler).transpose()?;
            let q = Pedido3d {
                tipo: if malha.is_some() { Tipo::Textura } else { Tipo::Imagem },
                provedor: LOCAL.into(),
                modelo: modelo.clone(),
                textura: !resto.iter().any(|x| x == "--sem-textura"),
                faces: valor("--faces"),
                ..Default::default()
            };
            let mut mudancas = t.assinar();
            let id = t.criar(q, Some(&imagem), malha.as_deref(), "exemplo").map_err(|f| f.mensagem)?.id;
            let mut cancelar = valor("--cancelar").map(|s| Duration::from_secs(s.into()));
            let mut ultima = String::new();
            loop {
                if cancelar.is_some_and(|c| t0.elapsed() > c) {
                    println!("{:7.1} s  cancelando", t0.elapsed().as_secs_f64());
                    t.cancelar(&id);
                    cancelar = None;
                }
                while let Ok(m) = mudancas.try_recv() {
                    if m.etapa != ultima {
                        println!("{:7.1} s  {} {:?}", t0.elapsed().as_secs_f64(), m.etapa, m.progresso);
                        ultima = m.etapa;
                    }
                }
                let x = t.tarefa(&id).ok_or("a tarefa sumiu")?;
                if x.estado.terminou() && x.fim_ms > 0 {
                    println!("{:7.1} s  {} {} {:?} {:?} {}", t0.elapsed().as_secs_f64(), x.estado.nome(), x.erro, x.resumo, x.arquivos, dados.join("3d").join("tarefas").join(&id).display());
                    return Ok(());
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        _ => Err("ação: baixar, gerar ou remover".into()),
    }
}
