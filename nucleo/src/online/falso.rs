//! Um provedor FALSO para os testes: um servidor HTTP mínimo em 127.0.0.1 que devolve respostas prontas (SSE ou
//! erro) e guarda o que recebeu. Nenhum teste do motor fala com um provedor de verdade.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Uma resposta pronta.
#[derive(Clone, Debug)]
pub struct Resposta {
    pub status: u16,
    pub cabecalhos: Vec<(String, String)>,
    /// o corpo, mandado linha a linha (com `pausa` entre elas)
    pub linhas: Vec<String>,
    pub pausa: Duration,
    /// um corpo binário, no lugar das linhas (com `pausa`, em partes)
    pub bruto: Option<Vec<u8>>,
}

impl Resposta {
    /// Um arquivo (o `.glb` que um provedor 3D entrega).
    pub fn bruta(tipo: &str, bytes: Vec<u8>) -> Self {
        Self { status: 200, cabecalhos: vec![("content-type".into(), tipo.into())], linhas: Vec::new(), pausa: Duration::ZERO, bruto: Some(bytes) }
    }

    /// Um fluxo SSE com estes eventos (`(evento, dado)`; evento vazio = só `data:`).
    pub fn sse(eventos: &[(&str, &str)]) -> Self {
        let mut linhas = Vec::new();
        for (e, d) in eventos {
            if !e.is_empty() {
                linhas.push(format!("event: {e}"));
            }
            linhas.push(format!("data: {d}"));
            linhas.push(String::new());
        }
        Self { status: 200, cabecalhos: vec![("content-type".into(), "text/event-stream".into())], linhas, pausa: Duration::ZERO, bruto: None }
    }

    pub fn json(status: u16, corpo: &str) -> Self {
        Self {
            status,
            cabecalhos: vec![("content-type".into(), "application/json".into())],
            linhas: vec![corpo.to_string()],
            pausa: Duration::ZERO,
            bruto: None,
        }
    }

    pub fn com_cabecalho(mut self, k: &str, v: &str) -> Self {
        self.cabecalhos.push((k.into(), v.into()));
        self
    }

    pub fn com_pausa(mut self, d: Duration) -> Self {
        self.pausa = d;
        self
    }
}

/// O que o servidor recebeu.
#[derive(Clone, Debug)]
pub struct Recebido {
    pub metodo: String,
    pub caminho: String,
    pub cabecalhos: Vec<(String, String)>,
    pub corpo: String,
}

impl Recebido {
    pub fn cabecalho(&self, k: &str) -> Option<&str> {
        self.cabecalhos.iter().find(|(a, _)| a.eq_ignore_ascii_case(k)).map(|(_, v)| v.as_str())
    }

    pub fn json(&self) -> serde_json::Value {
        serde_json::from_str(&self.corpo).unwrap_or_default()
    }
}

pub struct Servidor {
    pub url: String,
    respostas: Arc<Mutex<Vec<Resposta>>>,
    pub recebidos: Arc<Mutex<Vec<Recebido>>>,
}

impl Servidor {
    /// Sobe o servidor. Cada conexão consome a próxima resposta da fila (a última se repete).
    pub fn subir(respostas: Vec<Resposta>) -> Self {
        let ouvinte = TcpListener::bind("127.0.0.1:0").expect("porta livre");
        let url = format!("http://127.0.0.1:{}", ouvinte.local_addr().unwrap().port());
        let respostas = Arc::new(Mutex::new(respostas));
        let recebidos = Arc::new(Mutex::new(Vec::new()));
        let (r2, rec2) = (respostas.clone(), recebidos.clone());
        std::thread::spawn(move || {
            for c in ouvinte.incoming() {
                let Ok(mut c) = c else { continue };
                let (r3, rec3) = (r2.clone(), rec2.clone());
                std::thread::spawn(move || {
                    let mut leitor = BufReader::new(c.try_clone().unwrap());
                    let mut primeira = String::new();
                    if leitor.read_line(&mut primeira).unwrap_or(0) == 0 {
                        return;
                    }
                    let mut partes = primeira.split_whitespace();
                    let metodo = partes.next().unwrap_or_default().to_string();
                    let caminho = partes.next().unwrap_or_default().to_string();
                    let mut cabecalhos = Vec::new();
                    let mut tamanho = 0usize;
                    loop {
                        let mut l = String::new();
                        if leitor.read_line(&mut l).unwrap_or(0) == 0 {
                            break;
                        }
                        let l = l.trim_end();
                        if l.is_empty() {
                            break;
                        }
                        if let Some((k, v)) = l.split_once(':') {
                            if k.eq_ignore_ascii_case("content-length") {
                                tamanho = v.trim().parse().unwrap_or(0);
                            }
                            cabecalhos.push((k.trim().to_string(), v.trim().to_string()));
                        }
                    }
                    let mut corpo = vec![0u8; tamanho];
                    let _ = leitor.read_exact(&mut corpo);
                    rec3.lock().unwrap().push(Recebido { metodo, caminho, cabecalhos, corpo: String::from_utf8_lossy(&corpo).into() });
                    let r = {
                        let mut f = r3.lock().unwrap();
                        if f.len() > 1 { f.remove(0) } else { f[0].clone() }
                    };
                    let mut cab = format!("HTTP/1.1 {} X\r\nconnection: close\r\n", r.status);
                    for (k, v) in &r.cabecalhos {
                        cab.push_str(&format!("{k}: {v}\r\n"));
                    }
                    cab.push_str("\r\n");
                    if c.write_all(cab.as_bytes()).is_err() {
                        return;
                    }
                    // com pausa, o binário sai aos poucos: 100 ms de áudio de 24 kHz por vez
                    let parte = if r.pausa.is_zero() { usize::MAX } else { 4800 };
                    for b in r.bruto.iter().flat_map(|b| b.chunks(parte)) {
                        if c.write_all(b).is_err() || c.flush().is_err() {
                            return;
                        }
                        std::thread::sleep(r.pausa);
                    }
                    for l in &r.linhas {
                        if c.write_all(format!("{l}\n").as_bytes()).is_err() || c.flush().is_err() {
                            return;
                        }
                        if !r.pausa.is_zero() {
                            std::thread::sleep(r.pausa);
                        }
                    }
                    let _ = c.shutdown(std::net::Shutdown::Both);
                });
            }
        });
        Self { url, respostas, recebidos }
    }

    pub fn trocar(&self, respostas: Vec<Resposta>) {
        *self.respostas.lock().unwrap() = respostas;
    }

    pub fn recebidos(&self) -> Vec<Recebido> {
        self.recebidos.lock().unwrap().clone()
    }
}
