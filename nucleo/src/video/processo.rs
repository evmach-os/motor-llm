//! Um programa filho por vez, seguido linha a linha: cancelar é encerrá-lo, e ele entra num *job* do Windows — se o motor cair,
//! o sistema o encerra junto. O mesmo jeito de `imagens/gerar.rs`.

use super::*;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};

/// Por chamada: um trecho no modelo maior, com ele dividido em partes, pode passar de uma hora.
const PRAZO: Duration = Duration::from_secs(6 * 60 * 60);

pub fn interno(m: impl Into<String>) -> Falha {
    Falha::nova(ex::CodigoErro::Interno, m.into())
}

pub fn cancelada() -> Falha {
    Falha::nova(ex::CodigoErro::Cancelado, "cancelada: a geração parou e a memória foi solta")
}

/// Abre o processo e o segue até o fim, passando cada linha a `ver`. Devolve o log, que fica em `caminho_log`.
pub fn seguir(mut cmd: Command, caminho_log: &Path, parar: &dyn Fn() -> bool, ver: &mut dyn FnMut(&str)) -> Result<String, Falha> {
    let mut log = std::fs::File::create(caminho_log).map_err(|e| interno(format!("não deu para criar o log: {e}")))?;
    // a saída comum e a de erro no mesmo cano: o andamento e os avisos se dividem entre as duas
    let (mut leitura, escrita) = std::io::pipe().map_err(|e| interno(e.to_string()))?;
    cmd.stdin(Stdio::null()).stdout(escrita.try_clone().map_err(|e| interno(e.to_string()))?).stderr(escrita);
    crate::imagens::gerar::sem_janela(&mut cmd);
    let mut filho = cmd.spawn().map_err(|e| interno(format!("o programa de vídeo não abriu: {e}")))?;
    // solta a ponta de escrita daqui: o fim do cano passa a ser o fim do filho
    drop(cmd);
    // segurado até o fim da função: ao soltar, o sistema encerra o que sobrar
    let trabalho = crate::trabalho::Trabalho::com(&filho);
    if trabalho.is_none() {
        let _ = filho.kill();
        let _ = filho.wait();
        return Err(interno("o Windows não deixou ligar o processo ao motor"));
    }
    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    let leitor = std::thread::Builder::new().name("video saida".into()).spawn(move || {
        use std::io::{Read, Write};
        let mut buf = [0u8; 8192];
        while let Ok(n) = leitura.read(&mut buf) {
            if n == 0 || tx.send(buf[..n].to_vec()).is_err() {
                break;
            }
            let _ = log.write_all(&buf[..n]);
        }
    });
    let (ate, mut resto) = (Instant::now() + PRAZO, Vec::new());
    let r = loop {
        if leitor.is_err() {
            break Err(interno("não deu para acompanhar o programa de vídeo"));
        }
        if parar() {
            break Err(cancelada());
        }
        if Instant::now() > ate {
            break Err(interno("a geração de um trecho passou de 6 horas e foi encerrada").com_motivo("tempo_esgotado"));
        }
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(b) => {
                resto.extend(b);
                // o andamento dos passos reescreve a linha com \r
                while let Some(i) = resto.iter().position(|c| matches!(c, b'\r' | b'\n')) {
                    let l: Vec<u8> = resto.drain(..=i).collect();
                    ver(&String::from_utf8_lossy(&l));
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break Ok(()),
        }
    };
    if r.is_err() {
        let _ = filho.kill();
    }
    let fim = filho.wait();
    r?;
    let log = std::fs::read(caminho_log).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    if fim.as_ref().is_ok_and(|s| s.success()) {
        return Ok(log);
    }
    Err(explicar(&log, fim.ok().and_then(|s| s.code())))
}

/// Por que parou, a partir do log.
pub fn explicar(log: &str, codigo: Option<i32>) -> Falha {
    let m = crate::imagens::gerar::explicar(log, codigo);
    if m.starts_with("faltou memória") {
        return interno("faltou memória no meio da geração: feche programas que usam a placa, diminua o tamanho ou a duração, ou use um modelo mais leve").com_motivo("sem_memoria");
    }
    interno(m.replace("programa de imagens", "programa de vídeo"))
}

/// Da saída do `sd-cli` para a etapa e a parte feita (0..1) desta chamada.
#[derive(Default)]
pub struct Passos {
    amostrando: bool,
}

impl Passos {
    pub fn linha(&mut self, l: &str) -> Option<(String, f32)> {
        // ler o modelo, o texto e o vídeo antes; montar os quadros depois
        const ANTES: f32 = 0.12;
        const DEPOIS: f32 = 0.88;
        if l.contains("sampling started") {
            self.amostrando = true;
            return Some(("gerando".into(), ANTES));
        }
        if l.contains("sample completed") {
            self.amostrando = false;
            return Some(("montando os quadros".into(), DEPOIS));
        }
        if !self.amostrando {
            return l.contains("Detected model family").then(|| ("carregando o modelo".into(), 0.02));
        }
        // "  |=====>        | 3/9 -   1.18it/s - ETA 00:45"
        let (_, passo) = l.rsplit_once('|').filter(|_| l.contains("it/s") || l.contains("s/it"))?;
        let (n, de) = passo.split_whitespace().next()?.split_once('/')?;
        let (n, de): (f32, f32) = (n.parse().ok()?, de.parse().ok()?);
        (de > 0.0).then(|| (format!("gerando · passo {n} de {de}"), ANTES + (DEPOIS - ANTES) * (n / de).min(1.0)))
    }
}
