use std::{io, net::SocketAddr, sync::Arc, time::Duration};

use anyhow::Context;
use tokio::{
    net::{TcpListener, TcpStream},
    sync::Semaphore,
    task::JoinSet,
    time::{sleep, timeout},
};
use tokio_rustls::{TlsAcceptor, rustls::ServerConfig};
use tokio_util::sync::CancellationToken;

use crate::{
    acme,
    config::{Config, Timeouts, TlsMode},
    connection::ConnectionHandler,
    log,
    site::Site,
    tls,
};

/// Pause after a failed accept, typically because the process ran out of file descriptors.
const ACCEPT_RETRY_DELAY: Duration = Duration::from_millis(100);

pub struct Server {
    listener: TcpListener,
    site: Arc<Site>,
    tls: Option<TlsAcceptor>,
    acme: Option<acme::State>,
    max_connections: u16,
    timeouts: Arc<Timeouts>,
}

impl Server {
    /// Checks the whole configuration and starts listening, without accepting anyone yet.
    pub async fn bind(config: Config) -> anyhow::Result<Self> {
        let site = Site::open(&config.root, config.hidden_files)?;
        let (tls, acme) = prepare_tls(&site, config.tls)?;
        let listener = TcpListener::bind(config.listen)
            .await
            .with_context(|| format!("cannot listen on {}", config.listen))?;
        Ok(Self {
            listener,
            site: Arc::new(site),
            tls: tls.map(|config| TlsAcceptor::from(Arc::new(config))),
            acme,
            max_connections: config.max_connections,
            timeouts: Arc::new(config.timeouts),
        })
    }

    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.listener.local_addr()
    }

    /// Serves until `shutdown` is cancelled, then lets active responses finish within the grace period.
    pub async fn run(mut self, shutdown: CancellationToken) {
        self.announce();
        let mut background = JoinSet::new();
        if let Some(state) = self.acme.take() {
            background.spawn(acme::drive(state));
        }
        let mut connections = JoinSet::new();
        shutdown.run_until_cancelled(self.accept_forever(&mut connections, &shutdown)).await;
        drop(self.listener);
        log::info(format_args!("shutting down"));
        // Whatever outlives the grace period is aborted when the set is dropped.
        let _ = timeout(self.timeouts.shutdown_grace, wait_for_all(&mut connections)).await;
    }

    fn announce(&self) {
        let scheme = if self.tls.is_some() { "https" } else { "http" };
        if let Ok(address) = self.local_addr() {
            log::info(format_args!("serving {} on {scheme}://{address}", self.site.root().display()));
        }
    }

    async fn accept_forever(&self, connections: &mut JoinSet<()>, shutdown: &CancellationToken) {
        let handler = ConnectionHandler {
            site: self.site.clone(),
            tls: self.tls.clone(),
            timeouts: self.timeouts.clone(),
            shutdown: shutdown.clone(),
        };
        let slots = Arc::new(Semaphore::new(self.max_connections.into()));
        // The semaphore is never closed, so acquiring only ends with the server.
        while let Ok(slot) = slots.clone().acquire_owned().await {
            let (tcp, peer) = self.accept().await;
            let handler = handler.clone();
            connections.spawn(async move {
                handler.handle(tcp, peer).await;
                drop(slot);
            });
            discard_finished(connections);
        }
    }

    async fn accept(&self) -> (TcpStream, SocketAddr) {
        loop {
            match self.listener.accept().await {
                Ok(accepted) => return accepted,
                Err(error) => {
                    log::error(format_args!("cannot accept connection: {error}"));
                    sleep(ACCEPT_RETRY_DELAY).await;
                }
            }
        }
    }
}

fn prepare_tls(site: &Site, mode: TlsMode) -> anyhow::Result<(Option<ServerConfig>, Option<acme::State>)> {
    match mode {
        TlsMode::Off => Ok((None, None)),
        TlsMode::Files { cert, key } => {
            // A certificate file may also contain the private key.
            site.ensure_outside(&cert)?;
            site.ensure_outside(&key)?;
            Ok((Some(tls::config_from_files(&cert, &key)?), None))
        }
        TlsMode::Acme(options) => {
            acme::create_cache_directory(&options.cache)?;
            site.ensure_outside(&options.cache)?;
            let (state, config) = acme::prepare(&options)?;
            Ok((Some(config), Some(state)))
        }
    }
}

/// Frees the results of finished connections, which would otherwise pile up.
fn discard_finished(connections: &mut JoinSet<()>) {
    while connections.try_join_next().is_some() {}
}

async fn wait_for_all(connections: &mut JoinSet<()>) {
    while connections.join_next().await.is_some() {}
}
