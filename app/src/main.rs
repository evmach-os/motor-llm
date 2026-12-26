//! Motor LLM — o app de PC: o MESTRE dos modelos de linguagem desta máquina. Janela própria (sem
//! navegador), bandeja, e o gRPC externo para outros programas (`\\.\pipe\motor-llm` e 127.0.0.1:47950).
//!
//!   MotorLLM.exe [--dados <pasta>] [--na-bandeja] [--sem-janela] [--porta-painel <n>]
//!                      [--depuracao-remota <porta>]
//!
//! - Dados (configuração, modelos, registros): `dados\` ao lado do executável ou `%ProgramData%\Evmach\MotorLLM`. Na primeira
//!   abertura, sem nenhuma das duas, pergunta (onde.rs); com `--sem-janela`, fica ao lado do executável.
//! - Uma cópia por pasta de dados: abrir de novo só traz a janela que já existe para a frente.
//! - `--sem-janela`: só o motor (o painel em desenvolvimento usa `pnpm dev` na porta fixa 7879).

// Em release não abre console junto com a janela.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod janela;
mod onde;
mod telas;

use nucleo::config::Dados;
use protocolo::externo::Situacao;
use std::io::Write;
use std::path::{Path, PathBuf};

struct Argumentos {
    dados: Option<PathBuf>,
    janela: bool,
    na_bandeja: bool,
    porta_painel: Option<u16>,
    depuracao_remota: Option<u16>,
}

fn ler_argumentos() -> Result<Argumentos, String> {
    let mut a = Argumentos { dados: None, janela: true, na_bandeja: false, porta_painel: None, depuracao_remota: None };
    let mut it = std::env::args().skip(1);
    while let Some(x) = it.next() {
        match x.as_str() {
            "--dados" => a.dados = Some(it.next().map(PathBuf::from).ok_or("--dados precisa de uma pasta")?),
            "--na-bandeja" => a.na_bandeja = true,
            "--sem-janela" => a.janela = false,
            "--porta-painel" => a.porta_painel = Some(it.next().and_then(|p| p.parse().ok()).ok_or("--porta-painel precisa de um número")?),
            "--depuracao-remota" => a.depuracao_remota = Some(it.next().and_then(|p| p.parse().ok()).ok_or("--depuracao-remota precisa de uma porta")?),
            outro => {
                return Err(format!(
                    "argumento desconhecido: {outro}\nuso: [--dados <pasta>] [--na-bandeja] [--sem-janela] [--porta-painel <n>] [--depuracao-remota <porta>]"
                ));
            }
        }
    }
    Ok(a)
}

/// Trava de instância única: um arquivo aberto sem compartilhamento (o sistema solta sozinho quando o
/// processo morre, mesmo morto à força).
fn travar_instancia(dados: &Path) -> Option<std::fs::File> {
    let mut o = std::fs::OpenOptions::new();
    o.create(true).truncate(false).write(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        o.share_mode(0);
    }
    o.open(dados.join("motor-llm.instancia.trava")).ok()
}

/// Pede à cópia que já está aberta (porta gravada em `dados`) para mostrar a janela.
fn chamar_a_outra_copia(arquivo_porta: &Path) {
    let Some(porta) = std::fs::read_to_string(arquivo_porta).ok().and_then(|p| p.trim().parse::<u16>().ok()) else { return };
    if let Ok(mut s) = std::net::TcpStream::connect(("127.0.0.1", porta)) {
        let _ = s.set_write_timeout(Some(std::time::Duration::from_secs(3)));
        let _ = write!(s, "POST /api/janela/mostrar HTTP/1.1\r\nHost: 127.0.0.1:{porta}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    }
}

fn abrir_no_navegador(url: &str) {
    let _ = std::process::Command::new("cmd").args(["/C", "start", "", url]).spawn();
}

fn main() -> std::process::ExitCode {
    nucleo::preparar_processo();
    let a = match ler_argumentos() {
        Ok(a) => a,
        Err(m) => {
            eprintln!("{m}");
            return std::process::ExitCode::from(2);
        }
    };
    let pasta = match a.dados.clone().or_else(nucleo::pastas::conhecida) {
        None if a.janela => match onde::perguntar() {
            Some(p) => Some(p),
            None => return std::process::ExitCode::SUCCESS,
        },
        p => p,
    };
    let dados = match Dados::resolver(pasta) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("{e:#}");
            return std::process::ExitCode::FAILURE;
        }
    };
    let arquivo_porta = dados.raiz.join("motor-llm.instancia.porta");
    let Some(_trava) = travar_instancia(&dados.raiz) else {
        chamar_a_outra_copia(&arquivo_porta);
        return std::process::ExitCode::SUCCESS;
    };
    let Ok(execucao) = tokio::runtime::Builder::new_multi_thread().enable_all().build() else {
        return std::process::ExitCode::FAILURE;
    };
    let perfil_webview = dados.raiz.join("webview");
    let (janela_tx, mut janela_rx) = tokio::sync::mpsc::unbounded_channel::<telas::PedidoJanela>();
    let inicio = execucao.block_on(async {
        let nucleo = nucleo::Nucleo::iniciar(dados).map_err(|e| format!("{e:#}"))?;
        let cfg = nucleo.config();
        // o gRPC externo: se o pipe ou a porta estão ocupados, o app abre mesmo assim e mostra o aviso
        let acessos = match nucleo::transporte::abrir(nucleo.clone(), &cfg.tcp, &cfg.pipe).await {
            Ok(x) => {
                *nucleo.acessos.lock().unwrap() = serde_json::json!({ "tcp": x.tcp.map(|a| a.to_string()), "pipe": x.pipe });
                Some(x)
            }
            Err(e) => {
                nucleo.avisos.lock().unwrap().push(format!("gRPC externo fora do ar: {e}"));
                None
            }
        };
        let http = match nucleo::compativel::abrir(nucleo.clone(), &cfg.http).await {
            Ok(x) => x,
            Err(e) => {
                nucleo.avisos.lock().unwrap().push(format!("a API para o VS Code está fora do ar: {e}"));
                None
            }
        };
        nucleo.anunciar_http(http.as_ref());
        let porta = a.porta_painel.unwrap_or(if a.janela { 0 } else { 7879 });
        let painel = nucleo::painel::servir(nucleo.clone(), porta, telas::rotas(janela_tx)).await.map_err(|e| format!("painel: {e}"))?;
        Ok::<_, String>((nucleo, acessos, http, painel))
    });
    let (nucleo, acessos, http, painel) = match inicio {
        Ok(x) => x,
        Err(m) => {
            eprintln!("{m}");
            return std::process::ExitCode::FAILURE;
        }
    };
    let _ = std::fs::write(&arquivo_porta, painel.port().to_string());
    if a.janela && nucleo.comp.config().iniciar_com_windows {
        nucleo::sistema::atualizar_inicio_com_windows();
    }
    let url = format!("http://{painel}");
    eprintln!("Motor LLM {} — painel {url} · dados {}", nucleo::VERSAO_MOTOR, nucleo.comp.dados.raiz.display());

    let encerrar = {
        let (n, h) = (nucleo.clone(), execucao.handle().clone());
        move || {
            n.encerrar();
            if let Some(x) = &http {
                x.encerrar();
            }
            if let Some(x) = acessos {
                h.block_on(x.encerrar());
            }
        }
    };

    if a.janela {
        let resumo = {
            let n = nucleo.clone();
            Box::new(move || {
                let e = n.estado_motor();
                let prontos: Vec<String> = e
                    .modelos
                    .iter()
                    .filter(|m| m.situacao == Situacao::NaVram as i32 || m.situacao == Situacao::NaRam as i32)
                    .map(|m| format!("{} ({})", m.nome, m.dispositivo))
                    .collect();
                let modelos = if prontos.is_empty() { "nenhum modelo carregado".to_string() } else { prontos.join(", ") };
                format!("{modelos} · {} cliente(s)", e.clientes)
            }) as Box<dyn Fn() -> String>
        };
        let opcoes = janela::Opcoes {
            url: url.clone(),
            perfil_webview,
            na_bandeja: a.na_bandeja,
            depuracao_remota: a.depuracao_remota,
            resumo,
            ao_sair: Box::new(encerrar),
        };
        let falha = janela::executar(opcoes, |proxy| {
            execucao.spawn(async move {
                while let Some(p) = janela_rx.recv().await {
                    let s = match p {
                        telas::PedidoJanela::Mostrar => janela::Sinal::Mostrar,
                        telas::PedidoJanela::Sair => janela::Sinal::Sair,
                    };
                    if proxy.send_event(s).is_err() {
                        break;
                    }
                }
            });
        });
        // só chega aqui se a janela não abriu: plano B é o painel no navegador padrão
        let Err(m) = falha;
        eprintln!("{m} — abrindo o painel no navegador");
        abrir_no_navegador(&url);
    }
    execucao.block_on(async {
        let _ = tokio::signal::ctrl_c().await;
    });
    nucleo.encerrar();
    std::process::ExitCode::SUCCESS
}
