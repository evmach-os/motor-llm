//! Ferramentas do motor-llm. Rodam DENTRO do container (`.\rodar.ps1 -Acao xtask -- <comando>`).
//!
//!   cargo xtask baixar [--repo LiquidAI/LFM3-1.7B] [--destino /modelos]
//!
//! (o `converter --quant Q6_K` para GGUF entra na etapa 2)

use anyhow::{Context, Result, bail};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

const REPO_PADRAO: &str = "LiquidAI/LFM3-1.7B";
const DESTINO_PADRAO: &str = "/modelos";

/// Arquivos do repositório que o motor usa: pesos, config, tokenizador, template de chat e licença.
/// Fica de fora o resto (README, imagens, código Python — o motor é nosso; o código oficial de
/// referência mora em `referencias-modelos/<modelo>/`).
fn interessa(arquivo: &str) -> bool {
    !arquivo.contains('/')
        && (arquivo.ends_with(".safetensors")
            || arquivo.ends_with(".json")
            || arquivo.ends_with(".jinja")
            || arquivo.ends_with(".txt")
            || arquivo == "LICENSE")
}

/// Lista os arquivos do repositório pela API do Hugging Face.
fn listar(repo: &str) -> Result<Vec<String>> {
    let corpo = ureq::get(&format!("https://huggingface.co/api/models/{repo}/tree/main"))
        .call()?
        .into_body()
        .read_to_string()?;
    // [{"type":"file","path":"config.json",...}, ...] — sem serde: basta achar os "path".
    let arquivos: Vec<String> = corpo
        .split("\"path\":\"")
        .skip(1)
        .filter_map(|s| s.split('"').next())
        .map(String::from)
        .filter(|a| interessa(a))
        .collect();
    if arquivos.is_empty() {
        bail!("nenhum arquivo útil em {repo} (repositório existe? é público?)");
    }
    Ok(arquivos)
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("baixar") => baixar(&args[1..]),
        _ => {
            eprintln!("uso: cargo xtask baixar [--repo {REPO_PADRAO}] [--destino {DESTINO_PADRAO}]");
            bail!("comando desconhecido")
        }
    }
}

fn opcao(args: &[String], nome: &str, padrao: &str) -> String {
    args.windows(2).find(|w| w[0] == nome).map(|w| w[1].clone()).unwrap_or_else(|| padrao.to_string())
}

fn baixar(args: &[String]) -> Result<()> {
    let repo = opcao(args, "--repo", REPO_PADRAO);
    let pasta = PathBuf::from(opcao(args, "--destino", DESTINO_PADRAO)).join(repo.rsplit('/').next().unwrap());
    fs::create_dir_all(&pasta)?;
    println!("baixando {repo} → {}", pasta.display());

    for arquivo in listar(&repo)? {
        let url = format!("https://huggingface.co/{repo}/resolve/main/{arquivo}");
        let alvo = pasta.join(&arquivo);
        baixar_arquivo(&url, &alvo).with_context(|| format!("baixando {arquivo}"))?;
    }
    println!("ok — modelo em {}", pasta.display());
    Ok(())
}

fn baixar_arquivo(url: &str, alvo: &Path) -> Result<()> {
    let nome = alvo.file_name().unwrap().to_string_lossy().to_string();
    let resposta = ureq::get(url).call()?;
    let total: u64 = resposta
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);

    // Já baixado por inteiro? pula (o safetensors tem 3,5 GB).
    if total > 0 && alvo.metadata().map(|m| m.len() == total).unwrap_or(false) {
        println!("  {nome:<26} já existe ({} MB)", total / 1_000_000);
        return Ok(());
    }

    let parcial = alvo.with_extension("parcial");
    let mut saida = fs::File::create(&parcial)?;
    let mut leitor = resposta.into_body().into_reader();
    let mut buf = vec![0u8; 1 << 20];
    let (mut lidos, mut ultimo) = (0u64, 0u64);
    loop {
        let n = io::Read::read(&mut leitor, &mut buf)?;
        if n == 0 {
            break;
        }
        saida.write_all(&buf[..n])?;
        lidos += n as u64;
        if total > 0 && lidos - ultimo > 200_000_000 {
            ultimo = lidos;
            println!("  {nome:<26} {:>5.1}%", lidos as f64 * 100.0 / total as f64);
        }
    }
    saida.flush()?;
    if total > 0 && lidos != total {
        bail!("{nome}: baixou {lidos} de {total} bytes");
    }
    fs::rename(&parcial, alvo)?;
    println!("  {nome:<26} ok ({} KB)", lidos / 1000);
    Ok(())
}
