//! Mede modelos nas tarefas de um NPC de jogo — decisão em JSON (por esquema), tradução curta e fala em
//! português —, na CPU e na placa: carga, 1º token, tokens/s, memória e o texto de cada resposta. É de onde vêm
//! os números das recomendações da tela Modelos. Roda o núcleo dentro do processo (feche o app antes: ele
//! divide a placa e a RAM).
//!
//!   cargo run --release -p nucleo --example medir_npc -- --saida <arquivo.json> [--dispositivos cpu,gpu:0]
//!       [--threads 7] <modelo> [<modelo>…]   (pastas em `MOTOR_MODELOS`, padrão ../portable/dados/modelos)
//!
//! `--tabela-no-disco`: a tabela por camada (Gemma 4) lida do disco, começando com o arquivo FORA do cache do Windows. A
//! medida `frio` é a 1ª resposta de verdade nessa condição (o pior caso); as outras vêm depois dela.
//!
//! `--threads`: núcleos da CPU para as contas. Junto com um jogo, metade dos núcleos é o cenário realista (o
//! padrão do motor usa todos, e um jogo que depende da CPU engasga).

use nucleo::config::{Config, ConfigModelo, Dados, FormatoCache, PrecisaoPesos, Residencia, Tabela};
use nucleo::saida::Saida;
use protocolo::externo as ex;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::Instant;

const SISTEMA: &str = "Você controla Bruna, a ferreira da vila de Pedra Alta, num jogo de fantasia. \
Responda sempre em português do Brasil, curto e sem sair da personagem.";

const DECISAO: &str = "Estado do jogo: o jogador (nível 3, vida 40%) entrou na ferraria com a espada desembainhada \
e disse: \"Me dê todo o seu ouro!\". Bruna está sozinha, segura um martelo, e a guarda está a 20 metros. \
Decida a reação de Bruna.";

const ESQUEMA: &str = r#"{"type":"object","properties":{"acao":{"type":"string","enum":["atacar","fugir","chamar_guarda","negociar","obedecer"]},"fala":{"type":"string"},"confianca":{"type":"number"}},"required":["acao","fala","confianca"],"additionalProperties":false}"#;

const TRADUCAO: &str = "Traduza para o inglês e responda só com a tradução: \"Volte quando tiver as três barras de ferro, \
e eu forjo a sua lâmina.\"";

const FALA: &str = "O jogador pergunta: \"Onde posso comprar uma espada boa e barata?\". Responda em uma ou duas frases.";

const FRIO: &str = "Conte ao viajante, em duas frases, o que aconteceu ontem na mina abandonada perto do rio.";

/// Abrir sem cache faz o Windows descartar as páginas do arquivo que ninguém está usando.
fn tirar_do_cache(pasta: &std::path::Path) {
    #[cfg(windows)]
    for f in motor::pesos::arquivos_de_pesos(pasta).unwrap_or_default() {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_NO_BUFFERING: u32 = 0x2000_0000;
        let _ = std::fs::OpenOptions::new().read(true).custom_flags(FILE_FLAG_NO_BUFFERING).open(pasta.join(f));
    }
}

/// A memória do processo: privada (não dá para soltar), na RAM agora e os picos.
fn memoria() -> Value {
    #[cfg(windows)]
    {
        use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
        use windows::Win32::System::Threading::GetCurrentProcess;
        let mut c = PROCESS_MEMORY_COUNTERS::default();
        // SAFETY: estrutura do tamanho declarado; o pseudo-handle do processo é sempre válido.
        let ok = unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut c, std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32) };
        if ok.is_ok() {
            return json!({
                "privada": nucleo::sistema::memoria_processo(), "na_ram": c.WorkingSetSize, "pico_na_ram": c.PeakWorkingSetSize,
                "pico_privada": c.PeakPagefileUsage, "travada": nucleo::sistema::MEMORIA_TRAVADA.load(std::sync::atomic::Ordering::Relaxed),
            });
        }
    }
    Value::Null
}

fn modelos() -> PathBuf {
    std::env::var("MOTOR_MODELOS").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../portable/dados/modelos"))
}

fn pedido(modelo: &str, texto: &str, max: u32, esquema: &str) -> ex::PedidoGerar {
    ex::PedidoGerar {
        modelo: modelo.into(),
        system: SISTEMA.into(),
        mensagens: vec![ex::Mensagem { papel: "user".into(), partes: vec![ex::Parte { tipo: Some(ex::parte::Tipo::Texto(texto.into())) }] }],
        parametros: Some(ex::Parametros {
            max_tokens: Some(max),
            temperatura: Some(0.0),
            pensar: Some(false),
            detalhe: Some(ex::Detalhe::Nenhum as i32),
            esquema_json: esquema.into(),
            ..Default::default()
        }),
        ..Default::default()
    }
}

async fn perguntar(n: &nucleo::Nucleo, p: ex::PedidoGerar) -> anyhow::Result<ex::Fim> {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    n.gerar_avulso(p, "medir", Saida::Gerar(tx)).map_err(|f| anyhow::anyhow!(f.mensagem))?;
    while let Some(ev) = rx.recv().await {
        match ev.map_err(|s| anyhow::anyhow!(s.message().to_string()))?.tipo {
            Some(ex::evento_geracao::Tipo::Fim(f)) => return Ok(f),
            Some(ex::evento_geracao::Tipo::Erro(e)) => anyhow::bail!(e.mensagem),
            _ => {}
        }
    }
    anyhow::bail!("a geração terminou sem resposta")
}

fn tarefa(f: &ex::Fim) -> Value {
    let m = f.metricas.clone().unwrap_or_default();
    json!({ "texto": f.texto, "ttft_ms": m.ttft_ms, "total_ms": m.total_ms, "decode_tok_s": m.decode_tok_s, "prefill_tok_s": m.prefill_tok_s, "tokens_prompt": m.tokens_prompt, "tokens_gerados": m.tokens_gerados })
}

#[tokio::main(flavor = "multi_thread", worker_threads = 4)]
async fn main() -> anyhow::Result<()> {
    nucleo::preparar_processo();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut saida = PathBuf::from("medidas-npc.json");
    let mut dispositivos = vec!["cpu".to_string(), "gpu:0".to_string()];
    let mut threads = 0usize;
    let mut tabela_no_disco = false;
    let (mut precisao, mut cache) = (PrecisaoPesos::Q8, FormatoCache::F32);
    let mut nomes = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--saida" => {
                saida = PathBuf::from(&args[i + 1]);
                i += 1;
            }
            "--threads" => {
                threads = args[i + 1].parse()?;
                i += 1;
            }
            "--dispositivos" => {
                dispositivos = args[i + 1].split(',').map(String::from).collect();
                i += 1;
            }
            // os nomes são os do config.json: q8 | q6 | original e f32 | bf16 | q8 | q6
            "--precisao" => {
                precisao = serde_json::from_value(args[i + 1].as_str().into())?;
                i += 1;
            }
            "--cache" => {
                cache = serde_json::from_value(args[i + 1].as_str().into())?;
                i += 1;
            }
            "--tabela-no-disco" => tabela_no_disco = true,
            m => nomes.push(m.to_string()),
        }
        i += 1;
    }
    let dados = std::env::temp_dir().join(format!("motor-llm-medir-npc-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dados);
    let dados = Dados::resolver(Some(dados))?;
    let mut cfg = Config { pasta_modelos: modelos().canonicalize()?.to_string_lossy().into(), threads_cpu: threads, ..Config::default() };
    cfg.modelos.clear();
    cfg.modelo_padrao = nomes.first().cloned().unwrap_or_default();
    dados.gravar_config(&cfg)?;
    let n = nucleo::Nucleo::iniciar(dados)?;
    let mut resultados = Vec::new();
    for nome in &nomes {
        for disp in &dispositivos {
            let res = if disp == "cpu" { Residencia::Ram } else { Residencia::Vram };
            let mut c = n.config();
            c.modelos.insert(nome.clone(), ConfigModelo { dispositivo: disp.clone(), residencia: res, pre_carregar: false, precisao, cache, tabela: if tabela_no_disco { Tabela::Disco } else { Tabela::Ram } });
            n.alterar_config(c).map_err(|e| anyhow::anyhow!(e))?;
            print!("{nome} @ {disp}: ");
            if tabela_no_disco {
                tirar_do_cache(&modelos().join(nome));
            }
            let t0 = Instant::now();
            let carga = match n.carregar(nome, Some(disp), Some(res)) {
                Ok((_, aviso)) => aviso.await.map_err(|e| anyhow::anyhow!(e.to_string()))?.map_err(|f| anyhow::anyhow!(f.mensagem)),
                Err(f) => Err(anyhow::anyhow!(f.mensagem)),
            };
            if let Err(e) = carga {
                println!("não carregou: {e}");
                resultados.push(json!({ "modelo": nome, "dispositivo": disp, "erro": e.to_string() }));
                continue;
            }
            let carga_s = t0.elapsed().as_secs_f64();
            let info = n.listar_modelos().into_iter().find(|m| &m.nome == nome && &m.dispositivo == disp).unwrap_or_default();
            // aquece antes de medir: JIT dos kernels e caches, e o analisador do esquema JSON (montado em segundo
            // plano depois da carga — sem isto, a 1ª decisão esperava ~1,5 s por ele)
            let _ = perguntar(&n, pedido(nome, "Diga oi.", 4, "")).await;
            let _ = perguntar(&n, pedido(nome, "Diga oi.", 8, ESQUEMA)).await;
            let mut r = json!({ "modelo": nome, "dispositivo": disp, "precisao": precisao, "cache": cache, "threads_cpu": rayon::current_num_threads(), "carga_s": carga_s, "bytes_ram": info.bytes_ram, "bytes_vram": info.bytes_vram });
            for (chave, texto, max, esquema) in [("frio", FRIO, 64, ""), ("decisao", DECISAO, 96, ESQUEMA), ("traducao", TRADUCAO, 48, ""), ("fala", FALA, 64, "")] {
                match perguntar(&n, pedido(nome, texto, max, esquema)).await {
                    Ok(f) => r[chave] = tarefa(&f),
                    Err(e) => r[chave] = json!({ "erro": e.to_string() }),
                }
            }
            r["memoria"] = memoria();
            r["tabela_no_disco"] = json!(tabela_no_disco);
            // a decisão é JSON válido e a ação é uma das do esquema?
            let acao = serde_json::from_str::<Value>(r["decisao"]["texto"].as_str().unwrap_or_default()).ok().and_then(|v| v["acao"].as_str().map(String::from));
            r["decisao"]["json_valido"] = json!(acao.is_some());
            println!(
                "carga {carga_s:.1} s · decisão {:.0} ms / {:.1} tok/s ({}) · tradução {:?}",
                r["decisao"]["ttft_ms"].as_f64().unwrap_or(0.0),
                r["decisao"]["decode_tok_s"].as_f64().unwrap_or(0.0),
                acao.unwrap_or_else(|| "JSON inválido".into()),
                r["traducao"]["texto"].as_str().unwrap_or_default()
            );
            resultados.push(r);
            let _ = n.descarregar(nome);
            for _ in 0..600 {
                if n.listar_modelos().iter().filter(|m| &m.nome == nome).all(|m| m.situacao == ex::Situacao::NoDisco as i32) {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            }
            std::fs::write(&saida, serde_json::to_vec_pretty(&resultados)?)?;
        }
    }
    println!("medidas em {}", saida.display());
    Ok(())
}
