use std::{io, net::SocketAddr, sync::Arc};

use anyhow::Context;
use futures_util::future::{BoxFuture, FutureExt, OptionFuture};
use tokio::{sync::Semaphore, task::JoinSet};
use tokio_rustls::{TlsAcceptor, rustls::ServerConfig};
use tokio_util::sync::CancellationToken;

use crate::{
    access_log::AccessLog,
    acme,
    certificate::CertificateStore,
    config::{Config, TlsMode},
    connection::ConnectionHandler,
    endpoint::{Endpoint, listen},
    log,
    redirect::{HttpsRedirect, OwnHosts},
    router::{Router, Service},
    tls,
};

pub struct Server {
    router: Arc<Router>,
    main: Endpoint,
    redirect: Option<Endpoint>,
    certificate_upkeep: Option<BoxFuture<'static, ()>>,
}

/// Everything that follows from the chosen source of certificates.
struct TlsSetup {
    config: ServerConfig,
    hosts: OwnHosts,
    /// Renews or reloads the certificate for as long as it is polled.
    upkeep: BoxFuture<'static, ()>,
}

impl Server {
    /// Checks the whole configuration and starts listening, without accepting anyone yet.
    pub async fn bind(config: Config) -> anyhow::Result<Self> {
        let router = Arc::new(Router::open(config.sites)?);
        let tls = prepare_tls(&router, config.tls)?;
        if tls.is_none() && router.asks_for_passwords() {
            log::warning(format_args!("without TLS, passwords can be read by anyone on the network path"));
        }
        if let Some(file) = &config.access_log.file {
            router.ensure_outside(file)?;
        }
        let access_log = Arc::new(AccessLog::open(config.access_log)?);
        let timeouts = Arc::new(config.timeouts);
        let endpoint = |listener, tls, service| Endpoint {
            listener,
            handler: ConnectionHandler {
                service,
                tls,
                timeouts: Arc::clone(&timeouts),
                access_log: Arc::clone(&access_log),
                responses: Arc::new(Semaphore::new(config.max_connections.into())),
            },
            max_connections: config.max_connections,
        };

        let listener = listen(config.listen).await?;
        let https_port = listener.local_addr()?.port();
        let files = Service::Sites(router.clone());
        let Some(tls) = tls else {
            anyhow::ensure!(config.redirect_http.is_none(), "redirecting to HTTPS needs a certificate");
            return Ok(Self {
                router,
                main: endpoint(listener, None, files),
                redirect: None,
                certificate_upkeep: None,
            });
        };
        let redirect = match config.redirect_http {
            Some(address) => {
                let service = HttpsRedirect { hosts: tls.hosts, https_port };
                Some(endpoint(listen(address).await?, None, Service::HttpsRedirect(Arc::new(service))))
            }
            None => None,
        };
        let acceptor = TlsAcceptor::from(Arc::new(tls.config));
        let main = endpoint(listener, Some(acceptor), files);
        Ok(Self { router, main, redirect, certificate_upkeep: Some(tls.upkeep) })
    }

    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.main.local_addr()
    }

    /// Serves until `shutdown` is cancelled, then lets active responses finish within the grace period.
    pub async fn run(self, shutdown: CancellationToken) {
        self.announce();
        // Aborted when dropped at the end of this function.
        let mut background = JoinSet::new();
        if let Some(upkeep) = self.certificate_upkeep {
            background.spawn(upkeep);
        }
        let redirect = OptionFuture::from(self.redirect.map(|endpoint| endpoint.serve(shutdown.clone())));
        let router = &self.router;
        let farewell = shutdown.cancelled().map(|()| {
            log::info(format_args!("shutting down"));
            router.end_streams();
        });
        tokio::join!(self.main.serve(shutdown.clone()), redirect, farewell);
    }

    fn announce(&self) {
        let scheme = if self.main.handler.tls.is_some() { "https" } else { "http" };
        if let Ok(address) = self.main.local_addr() {
            for site in self.router.sites() {
                log::info(format_args!("serving {} on {scheme}://{address}", site.root().display()));
            }
        }
        if let Some(Ok(address)) = self.redirect.as_ref().map(Endpoint::local_addr) {
            log::info(format_args!("redirecting http://{address} to https"));
        }
    }
}

fn prepare_tls(router: &Router, mode: TlsMode) -> anyhow::Result<Option<TlsSetup>> {
    match mode {
        TlsMode::Off => Ok(None),
        TlsMode::Files(files) => {
            for pair in &files {
                // A certificate file may also contain the private key.
                router.ensure_outside(&pair.cert)?;
                router.ensure_outside(&pair.key)?;
            }
            let store = Arc::new(CertificateStore::load(files)?);
            Ok(Some(TlsSetup {
                config: tls::server_config(store.clone())?,
                hosts: OwnHosts::Certificates(store.clone()),
                upkeep: store.watch().boxed(),
            }))
        }
        TlsMode::Acme(options) => {
            router.ensure_outside(&options.cache)?;
            let (state, config) = acme::prepare(&options)?;
            acme::create_cache_directory(&options.cache).context("cannot prepare ACME")?;
            let hosts = OwnHosts::Domains(options.domains);
            Ok(Some(TlsSetup { config, hosts, upkeep: acme::drive(state).boxed() }))
        }
    }
}
