//! Gera texto com o motor (modelo em `MOTOR_MODELO`).
//!
//!   gerar [--dispositivo cpu|gpu] [--precisao q8|q6|original] [--cache f32|bf16|q8|q6] [--tokens N] [--cru] "texto"
//!
//! Por padrão o texto vira uma mensagem de chat pelo `chat_template.jinja` do modelo; `--cru`
//! continua o texto como está. Mede à parte o PREFILL (prompt inteiro) e o DECODE (token a token).

use anyhow::{Result, anyhow, bail};
use motor::{ops, pasta_modelo, prompt_chat, tokenizador, tokens_de_fim};
use std::io::Write;
use std::time::Instant;

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (mut dispositivo, mut maximo, mut cru, mut texto) = ("cpu".to_string(), 64usize, false, None);
    // --rastro: mostra cada etapa (prompt renderizado, tokens, candidatos a cada passo) em stderr
    let mut rastro = false;
    let mut i = 0;
    let mut precisao = motor::Precisao::Original;
    let mut cache = motor::FormatoCache::F32;
    while i < args.len() {
        match args[i].as_str() {
            "--dispositivo" => {
                dispositivo = args[i + 1].clone();
                i += 1;
            }
            "--tokens" => {
                maximo = args[i + 1].parse()?;
                i += 1;
            }
            "--precisao" => {
                precisao = motor::Precisao::de(&args[i + 1]).ok_or_else(|| anyhow!("precisão desconhecida: {} (q8 | q6 | original)", args[i + 1]))?;
                i += 1;
            }
            "--cache" => {
                cache = motor::FormatoCache::de(&args[i + 1]).ok_or_else(|| anyhow!("formato de cache desconhecido: {} (f32 | bf16 | q8 | q6)", args[i + 1]))?;
                i += 1;
            }
            "--cru" => cru = true,
            "--rastro" => rastro = true,
            outro => texto = Some(outro.to_string()),
        }
        i += 1;
    }
    let Some(texto) = texto else { bail!("uso: gerar [--dispositivo cpu|gpu] [--precisao q8|q6|original] [--cache f32|bf16|q8|q6] [--tokens N] [--cru] \"texto\"") };

    let pasta = pasta_modelo();
    let t0 = Instant::now();
    let modelo = motor::com_cache(cache, || motor::carregar_com(&pasta, precisao))?;
    let tok = tokenizador(&pasta)?;
    let fim = tokens_de_fim(&pasta, &tok);
    eprintln!("{} · carregado em {:.1} s", modelo.descricao(), t0.elapsed().as_secs_f64());

    let (dispositivo, calc) = motor::dispositivo(Some(&dispositivo))?;
    if dispositivo.starts_with("gpu") {
        let d = motor::aquecer(modelo.as_ref(), calc.as_ref());
        eprintln!("GPU: aquecimento (pesos para a placa + JIT dos kernels) em {:.1} s", d.as_secs_f64());
    }

    // chat: o template já põe os tokens especiais (BOS etc.); cru: o tokenizador decide
    let entrada = if cru { texto.clone() } else { prompt_chat(&pasta, &texto)? };
    let ids: Vec<u32> = tok.encode(entrada.as_str(), cru).map_err(anyhow::Error::msg)?.get_ids().to_vec();
    if rastro {
        eprintln!("[rastro] tokens de fim: {fim:?}");
        eprintln!("[rastro] prompt renderizado ({} caracteres): {entrada:?}", entrada.len());
        eprintln!("[rastro] {} tokens:", ids.len());
        for (i, id) in ids.iter().enumerate() {
            eprintln!("[rastro]   {i:>3}  id {id:>6}  {:?}", tok.id_to_token(*id).unwrap_or_default());
        }
    }

    let mut estado = modelo.novo_estado();
    let t = Instant::now();
    let mut logits = modelo.forward(calc.as_ref(), &ids, &mut estado, None);
    let prefill = t.elapsed().as_secs_f64();

    if cru {
        print!("{texto}");
    }
    let t = Instant::now();
    let (mut gerados, mut impresso) = (Vec::new(), String::new());
    for _ in 0..maximo {
        let prox = ops::argmax(&logits) as u32; // guloso
        if rastro {
            // softmax só para mostrar: probabilidade dos 3 candidatos mais altos
            let max = logits.iter().copied().fold(f32::NEG_INFINITY, f32::max);
            let soma: f32 = logits.iter().map(|l| (l - max).exp()).sum();
            let mut idx: Vec<usize> = (0..logits.len()).collect();
            idx.select_nth_unstable_by(2, |a, b| logits[*b].total_cmp(&logits[*a]));
            idx.truncate(3);
            idx.sort_by(|a, b| logits[*b].total_cmp(&logits[*a]));
            let cand: Vec<String> = idx
                .iter()
                .map(|&i| format!("{:?} {:.1}%", tok.id_to_token(i as u32).unwrap_or_default(), 100.0 * (logits[i] - max).exp() / soma))
                .collect();
            eprintln!("[rastro] passo {:>3} (pos {:>3}): {}", gerados.len(), estado.posicao, cand.join(" · "));
        }
        if fim.contains(&prox) {
            break;
        }
        gerados.push(prox);
        // decodifica tudo e imprime só o pedaço novo (um token pode ser meio caractere UTF-8)
        let atual = tok.decode(&gerados, false).map_err(anyhow::Error::msg)?;
        if let Some(novo) = atual.strip_prefix(&impresso) {
            print!("{novo}");
            std::io::stdout().flush()?;
        }
        impresso = atual;
        logits = modelo.forward(calc.as_ref(), &[prox], &mut estado, None);
    }
    let decode = t.elapsed().as_secs_f64();
    println!();
    eprintln!(
        "\nprefill: {} tokens em {:.2} s ({:.1} tok/s) · decode: {} tokens em {:.2} s ({:.2} tok/s) · {dispositivo} · pesos {} ({:.0} MB) · cache {} ({:.1} MB)",
        ids.len(),
        prefill,
        ids.len() as f64 / prefill,
        gerados.len(),
        decode,
        gerados.len() as f64 / decode.max(1e-9),
        precisao.nome(),
        modelo.bytes_pesos() as f64 / 1e6,
        cache.nome(),
        estado.bytes() as f64 / 1e6
    );
    Ok(())
}
