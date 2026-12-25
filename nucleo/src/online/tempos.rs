//! Os tempos de rede de um pedido: DNS, conexão (TCP) e TLS medidos separados, por dentro do `ureq` (cada elo da
//! cadeia de conexão passa por um marcador). A conexão roda na mesma thread do pedido: as marcas ficam numa variável
//! da thread, e quem fez o pedido as recolhe no fim. Conexão reaproveitada (keep-alive) não passa por aqui: os três
//! ficam sem valor — a tela diz "conexão reaproveitada", não zero.

use std::cell::RefCell;
use std::time::Instant;
use ureq::Error;
use ureq::config::Config;
use ureq::http::Uri;
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{
    ConnectProxyConnector, ConnectionDetails, Connector, NextTimeout, RustlsConnector, TcpConnector, Transport,
};

/// Milissegundos de cada parte; `None` = não aconteceu (ou não deu para medir).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TemposRede {
    pub dns_ms: Option<f64>,
    pub tcp_ms: Option<f64>,
    pub tls_ms: Option<f64>,
}

#[derive(Default)]
struct Marcas {
    tempos: TemposRede,
    ultima: Option<Instant>,
}

thread_local! {
    static MARCAS: RefCell<Marcas> = RefCell::default();
}

/// Zera as marcas desta thread (antes do pedido).
pub fn comecar() {
    MARCAS.with(|m| *m.borrow_mut() = Marcas::default());
}

/// O que foi medido nesta thread desde `comecar`.
pub fn recolher() -> TemposRede {
    MARCAS.with(|m| m.borrow().tempos)
}

#[derive(Debug, Default)]
struct ResolvedorMedido(DefaultResolver);

impl Resolver for ResolvedorMedido {
    fn resolve(&self, uri: &Uri, config: &Config, timeout: NextTimeout) -> Result<ResolvedSocketAddrs, Error> {
        let t = Instant::now();
        let r = self.0.resolve(uri, config, timeout);
        MARCAS.with(|m| {
            let mut m = m.borrow_mut();
            m.tempos.dns_ms = Some(t.elapsed().as_secs_f64() * 1000.0);
            m.ultima = Some(Instant::now());
        });
        r
    }
}

#[derive(Clone, Copy, Debug)]
enum Elo {
    Tcp,
    Tls,
}

/// Um elo que não mexe na conexão: só anota quanto passou desde o elo anterior.
#[derive(Debug)]
struct Marcador(Elo);

impl<In: Transport> Connector<In> for Marcador {
    type Out = In;

    fn connect(&self, detalhes: &ConnectionDetails, antes: Option<In>) -> Result<Option<In>, Error> {
        MARCAS.with(|m| {
            let mut m = m.borrow_mut();
            let ms = m.ultima.map(|u| u.elapsed().as_secs_f64() * 1000.0);
            match self.0 {
                Elo::Tcp => m.tempos.tcp_ms = ms,
                Elo::Tls if detalhes.needs_tls() => m.tempos.tls_ms = ms,
                Elo::Tls => {}
            }
            m.ultima = Some(Instant::now());
        });
        Ok(antes)
    }
}

/// O cliente HTTP com os marcadores no meio da cadeia (proxy → TCP → TLS: a mesma do cliente padrão).
pub fn agente(config: Config) -> ureq::Agent {
    let cadeia = ()
        .chain(ConnectProxyConnector::default())
        .chain(TcpConnector::default())
        .chain(Marcador(Elo::Tcp))
        .chain(RustlsConnector::default())
        .chain(Marcador(Elo::Tls));
    ureq::Agent::with_parts(config, cadeia, ResolvedorMedido::default())
}
