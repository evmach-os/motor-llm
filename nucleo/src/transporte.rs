//! Os acessos ao gRPC externo: named pipe (`\\.\pipe\motor-llm`) e TCP (`127.0.0.1:47950`), ao mesmo tempo.
//! Mesmo desenho do Control API do modbridge (`mb-server/src/transport.rs`): o tonic serve um fluxo de
//! conexões que vem de um laço de accept do pipe.

use crate::Nucleo;
use crate::servidor::Servico;
use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use tonic::transport::server::TcpIncoming;

pub const PREFIXO_PIPE: &str = r"\\.\pipe\";

/// `motor-llm` → `\\.\pipe\motor-llm` (um caminho que já começa com o prefixo fica como está).
pub fn caminho_pipe(nome: &str) -> String {
    if nome.starts_with(PREFIXO_PIPE) { nome.to_string() } else { format!("{PREFIXO_PIPE}{nome}") }
}

/// Os acessos abertos.
pub struct Acessos {
    pub tcp: Option<SocketAddr>,
    pub pipe: Option<String>,
    cancelar: CancellationToken,
    tarefas: Vec<JoinHandle<()>>,
}

impl Acessos {
    pub async fn encerrar(self) {
        self.cancelar.cancel();
        for t in self.tarefas {
            let _ = tokio::time::timeout(std::time::Duration::from_secs(2), t).await;
        }
    }
}

fn roteador(nucleo: &Arc<Nucleo>) -> tonic::transport::server::Router {
    tonic::transport::Server::builder().tcp_nodelay(true).http2_adaptive_window(Some(true)).add_service(Servico::servidor(nucleo.clone()))
}

/// Abre o TCP (se `tcp` não é vazio) e o pipe (se `pipe` não é vazio).
pub async fn abrir(nucleo: Arc<Nucleo>, tcp: &str, pipe: &str) -> io::Result<Acessos> {
    let cancelar = CancellationToken::new();
    let mut tarefas = Vec::new();
    let mut endereco = None;
    if !tcp.trim().is_empty() {
        let addr: SocketAddr = tcp.trim().parse().map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, format!("endereço TCP inválido: {tcp}")))?;
        let ouvinte = tokio::net::TcpListener::bind(addr)
            .await
            .map_err(|e| io::Error::new(e.kind(), format!("a porta {addr} está ocupada ou bloqueada ({e}); troque em Configurações")))?;
        let local = ouvinte.local_addr()?;
        let entrada = TcpIncoming::from(ouvinte).with_nodelay(Some(true));
        let r = roteador(&nucleo);
        let c = cancelar.clone();
        tarefas.push(tokio::spawn(async move {
            let _ = r.serve_with_incoming_shutdown(entrada, async move { c.cancelled().await }).await;
        }));
        endereco = Some(local);
    }
    let mut caminho = None;
    if !pipe.trim().is_empty() {
        let p = caminho_pipe(pipe.trim());
        servir_pipe(&nucleo, &p, &cancelar, &mut tarefas)
            .map_err(|e| io::Error::new(e.kind(), format!("o pipe {p} não abriu (outra cópia do motor aberta?): {e}")))?;
        caminho = Some(p);
    }
    Ok(Acessos { tcp: endereco, pipe: caminho, cancelar, tarefas })
}

#[cfg(windows)]
fn servir_pipe(nucleo: &Arc<Nucleo>, caminho: &str, cancelar: &CancellationToken, tarefas: &mut Vec<JoinHandle<()>>) -> io::Result<()> {
    use tokio::sync::mpsc;
    use tokio_stream::wrappers::ReceiverStream;
    let primeiro = pipe::criar_primeiro(caminho)?;
    let (tx, rx) = mpsc::channel::<io::Result<pipe::Conexao>>(16);
    tarefas.push(tokio::spawn(pipe::aceitar(caminho.to_string(), primeiro, tx, cancelar.clone())));
    let r = roteador(nucleo);
    let c = cancelar.clone();
    tarefas.push(tokio::spawn(async move {
        let _ = r.serve_with_incoming_shutdown(ReceiverStream::new(rx), async move { c.cancelled().await }).await;
    }));
    Ok(())
}

#[cfg(not(windows))]
fn servir_pipe(_n: &Arc<Nucleo>, _c: &str, _x: &CancellationToken, _t: &mut Vec<JoinHandle<()>>) -> io::Result<()> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "named pipe só no Windows"))
}

/// Named pipe do Windows adaptado ao `serve_with_incoming` do tonic.
#[cfg(windows)]
mod pipe {
    use std::io;
    use std::pin::Pin;
    use std::task::{Context, Poll};
    use std::time::Duration;
    use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
    use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
    use tokio::sync::mpsc;
    use tokio_util::sync::CancellationToken;
    use tonic::transport::server::Connected;

    #[derive(Clone, Debug)]
    pub struct InfoPipe;

    pub struct Conexao(NamedPipeServer);

    impl Connected for Conexao {
        type ConnectInfo = InfoPipe;
        fn connect_info(&self) -> Self::ConnectInfo {
            InfoPipe
        }
    }

    impl AsyncRead for Conexao {
        fn poll_read(self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
            Pin::new(&mut self.get_mut().0).poll_read(cx, buf)
        }
    }

    impl AsyncWrite for Conexao {
        fn poll_write(self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<io::Result<usize>> {
            Pin::new(&mut self.get_mut().0).poll_write(cx, buf)
        }
        fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
            Pin::new(&mut self.get_mut().0).poll_flush(cx)
        }
        fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
            Pin::new(&mut self.get_mut().0).poll_shutdown(cx)
        }
        fn poll_write_vectored(self: Pin<&mut Self>, cx: &mut Context<'_>, bufs: &[io::IoSlice<'_>]) -> Poll<io::Result<usize>> {
            Pin::new(&mut self.get_mut().0).poll_write_vectored(cx, bufs)
        }
        fn is_write_vectored(&self) -> bool {
            self.0.is_write_vectored()
        }
    }

    /// A primeira instância falha se outro processo já tem o pipe (uma cópia do motor por pipe).
    pub fn criar_primeiro(caminho: &str) -> io::Result<NamedPipeServer> {
        ServerOptions::new().first_pipe_instance(true).create(caminho)
    }

    fn criar_proximo(caminho: &str) -> io::Result<NamedPipeServer> {
        ServerOptions::new().create(caminho)
    }

    /// Espera clientes; cada conexão vira um item do fluxo do tonic, e uma nova instância do pipe é criada
    /// antes de entregar a anterior.
    pub async fn aceitar(caminho: String, primeiro: NamedPipeServer, tx: mpsc::Sender<io::Result<Conexao>>, cancelar: CancellationToken) {
        let mut servidor = primeiro;
        loop {
            let r = tokio::select! {
                _ = cancelar.cancelled() => None,
                r = servidor.connect() => Some(r),
            };
            match r {
                None => break,
                Some(Ok(())) => {
                    let proximo = loop {
                        match criar_proximo(&caminho) {
                            Ok(p) => break p,
                            Err(_) if !cancelar.is_cancelled() => tokio::time::sleep(Duration::from_millis(200)).await,
                            Err(_) => return,
                        }
                    };
                    let conexao = std::mem::replace(&mut servidor, proximo);
                    if tx.send(Ok(Conexao(conexao))).await.is_err() {
                        break;
                    }
                }
                Some(Err(_)) => {
                    servidor = loop {
                        match criar_proximo(&caminho) {
                            Ok(p) => break p,
                            Err(_) if !cancelar.is_cancelled() => tokio::time::sleep(Duration::from_millis(200)).await,
                            Err(_) => return,
                        }
                    };
                }
            }
        }
    }
}

#[cfg(test)]
mod testes {
    #[test]
    fn caminho_do_pipe() {
        assert_eq!(super::caminho_pipe("motor-llm"), r"\\.\pipe\motor-llm");
        assert_eq!(super::caminho_pipe(r"\\.\pipe\x"), r"\\.\pipe\x");
    }
}
