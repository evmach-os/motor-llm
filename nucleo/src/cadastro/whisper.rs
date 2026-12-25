//! O teste de um Whisper adicionado, noutro processo: com um arquivo corrompido, o ggml encerra o processo inteiro, e aí quem cai é
//! este filho, não o motor.

use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

const ARGUMENTO: &str = "--conferir-whisper";
const PRAZO: Duration = Duration::from_secs(5 * 60);

/// Chamar no começo do `main`: se este processo é o filho do teste, faz o teste e sai.
pub fn se_for_o_filho() {
    let mut args = std::env::args_os().skip(1);
    if args.next().is_none_or(|a| a != ARGUMENTO) {
        return;
    }
    let r = args.next().ok_or_else(|| "faltou o arquivo".to_string()).and_then(|p| testar(Path::new(&p)));
    if let Err(e) = &r {
        eprintln!("{e}");
    }
    std::process::exit(i32::from(r.is_err()));
}

/// Abre e transcreve um segundo de um tom baixo: passa por todas as camadas.
fn testar(p: &Path) -> Result<(), String> {
    let mut m = fala::Modelo::abrir(p)?;
    let som: Vec<f32> = (0..fala::TAXA).map(|i| (i as f32 * 0.17).sin() * 0.05).collect();
    m.transcrever(&som, "pt", "", 4, &AtomicBool::new(false)).map(|_| ())
}

/// Abre este mesmo programa como filho e espera o veredito dele.
pub fn conferir(p: &Path, parar: &dyn Fn() -> bool) -> Result<(), String> {
    if !fala::cpu_serve() {
        return Err("a transcrição de fala precisa de um processador com AVX2".into());
    }
    let exe = std::env::current_exe().map_err(|e| format!("não achei o programa do motor para o teste: {e}"))?;
    let mut cmd = Command::new(exe);
    cmd.arg(ARGUMENTO).arg(p).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // sem janela
    }
    let mut filho = cmd.spawn().map_err(|e| format!("não deu para começar o teste do modelo: {e}"))?;
    let trabalho = crate::trabalho::Trabalho::com(&filho);
    let ate = Instant::now() + PRAZO;
    let r = loop {
        match filho.try_wait() {
            Ok(Some(s)) if s.success() => break Ok(()),
            Ok(Some(_)) => break Err("o arquivo não funciona no whisper.cpp: está corrompido ou é de outra versão".into()),
            Err(e) => break Err(format!("o teste do modelo falhou: {e}")),
            Ok(None) if trabalho.is_none() => break Err("o Windows não deixou ligar o teste ao motor".into()),
            Ok(None) if parar() => break Err("cancelado".into()),
            Ok(None) if Instant::now() > ate => break Err("o teste do modelo passou de 5 minutos".into()),
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
        }
    };
    if r.is_err() {
        let _ = filho.kill();
        let _ = filho.wait();
    }
    r
}
