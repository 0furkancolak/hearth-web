use std::{io, net::SocketAddr, sync::Arc};

use futures_util::future::{BoxFuture, FutureExt, OptionFuture};
use tokio::{sync::Semaphore, task::JoinSet};
use tokio_rustls::{TlsAcceptor, rustls::ServerConfig};
use tokio_util::sync::CancellationToken;

use crate::{
    access_log::AccessLog,
    acme,
    browser::open_browser,
    certificate::CertificateStore,
    config::{Config, TlsMode, Welcome},
    connection::ConnectionHandler,
    endpoint::{Endpoint, listen},
    log,
    redirect::{HttpsRedirect, OwnHosts},
    reload::{FixedSettings, Reloader, SharedRouter},
    router::{Router, Service},
    tls,
    welcome::show_network_address,
};

pub struct Server {
    router: Arc<SharedRouter>,
    access_log: Arc<AccessLog>,
    settings: FixedSettings,
    main: Endpoint,
    redirect: Option<Endpoint>,
    certificate_upkeep: Option<BoxFuture<'static, ()>>,
    welcome: Welcome,
}

/// Everything that follows from the chosen source of certificates.
struct TlsSetup {
    config: ServerConfig,
    hosts: OwnHosts,
    /// Renews or reloads the certificate for as long as it is polled.
    upkeep: BoxFuture<'static, ()>,
}

/// What could be prepared without changing anything on disk or on the network.
struct Prepared {
    settings: FixedSettings,
    router: Router,
    tls: Option<TlsSetup>,
}

/// Finds mistakes in a configuration without serving it.
pub fn check(config: Config) -> anyhow::Result<()> {
    prepare(config).map(drop)
}

fn prepare(config: Config) -> anyhow::Result<Prepared> {
    let settings = FixedSettings::of(&config);
    let router = Router::open(config.sites)?;
    settings.ensure_private(&router)?;
    let tls = prepare_tls(config.tls)?;
    anyhow::ensure!(
        config.redirect_http.is_none() || tls.is_some(),
        "redirecting to HTTPS needs a certificate"
    );
    settings.warn_about_passwords(&router);
    if let Some(file) = &config.source
        && router.ensure_outside(file).is_err()
    {
        log::warning(format_args!("{} is inside a served directory, visitors may read it", file.display()));
    }
    Ok(Prepared { settings, router, tls })
}

fn prepare_tls(mode: TlsMode) -> anyhow::Result<Option<TlsSetup>> {
    match mode {
        TlsMode::Off => Ok(None),
        TlsMode::Files(files) => {
            let store = Arc::new(CertificateStore::load(files)?);
            Ok(Some(TlsSetup {
                config: tls::server_config(store.clone())?,
                hosts: OwnHosts::Certificates(store.clone()),
                upkeep: store.watch().boxed(),
            }))
        }
        TlsMode::Acme(options) => {
            let (state, config) = acme::prepare(&options)?;
            let hosts = OwnHosts::Domains(options.domains);
            Ok(Some(TlsSetup { config, hosts, upkeep: acme::drive(state).boxed() }))
        }
    }
}

impl Server {
    /// Checks the whole configuration and starts listening, without accepting anyone yet.
    pub async fn bind(config: Config) -> anyhow::Result<Self> {
        let (listen_address, redirect_address) = (config.listen, config.redirect_http);
        let (max_connections, welcome) = (config.max_connections, config.welcome);
        let timeouts = Arc::new(config.timeouts.clone());
        let access_log_options = config.access_log.clone();
        let acme_cache = match &config.tls {
            TlsMode::Acme(options) => Some(options.cache.clone()),
            _ => None,
        };
        let Prepared { settings, router, tls } = prepare(config)?;
        if let Some(cache) = acme_cache {
            acme::create_cache_directory(&cache)?;
        }
        let access_log = Arc::new(AccessLog::open(access_log_options)?);
        let router = Arc::new(SharedRouter::new(router));
        let endpoint = |listener, tls, service| Endpoint {
            listener,
            handler: ConnectionHandler {
                service,
                tls,
                timeouts: Arc::clone(&timeouts),
                access_log: Arc::clone(&access_log),
                responses: Arc::new(Semaphore::new(max_connections.into())),
            },
            max_connections,
        };

        let listener = listen(listen_address).await?;
        let https_port = listener.local_addr()?.port();
        let mut acceptor = None;
        let mut redirect = None;
        let mut certificate_upkeep = None;
        if let Some(tls) = tls {
            if let Some(address) = redirect_address {
                let service = Arc::new(HttpsRedirect { hosts: tls.hosts, https_port });
                redirect = Some(endpoint(listen(address).await?, None, Service::HttpsRedirect(service)));
            }
            acceptor = Some(TlsAcceptor::from(Arc::new(tls.config)));
            certificate_upkeep = Some(tls.upkeep);
        }
        let main = endpoint(listener, acceptor, Service::Sites(router.clone()));
        Ok(Self { router, access_log, settings, main, redirect, certificate_upkeep, welcome })
    }

    /// Whether anyone could want the log file to be reopened.
    pub fn logs_to_file(&self) -> bool {
        self.settings.logs_to_file()
    }

    /// Allows changing the sites while [`Self::run`] is busy.
    pub fn reloader(&self) -> Reloader {
        Reloader {
            router: self.router.clone(),
            access_log: self.access_log.clone(),
            running: self.settings.clone(),
        }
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
            router.current().end_streams();
        });
        tokio::join!(self.main.serve(shutdown.clone()), redirect, farewell);
    }

    fn announce(&self) {
        let scheme = if self.main.handler.tls.is_some() { "https" } else { "http" };
        if let Ok(address) = self.main.local_addr() {
            for site in self.router.current().sites() {
                log::info(format_args!("serving {} on {scheme}://{address}", site.root().display()));
            }
            if self.welcome.shows_network_address {
                show_network_address(scheme, address.port());
            }
            if self.welcome.opens_browser {
                open_browser(scheme, address);
            }
        }
        if let Some(Ok(address)) = self.redirect.as_ref().map(Endpoint::local_addr) {
            log::info(format_args!("redirecting http://{address} to https"));
        }
    }
}
