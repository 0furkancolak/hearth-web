//! Applies changed settings to a running server.

use std::{
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::{Arc, PoisonError, RwLock},
};

use crate::{
    access_log::{AccessLog, AccessLogOptions},
    config::{Config, TlsMode},
    log,
    router::Router,
    settings::Settings,
};

/// The router in use. Requests that already started finish with the one they began with.
pub struct SharedRouter {
    current: RwLock<Arc<Router>>,
}

impl SharedRouter {
    pub fn new(router: Router) -> Self {
        Self { current: RwLock::new(Arc::new(router)) }
    }

    pub fn current(&self) -> Arc<Router> {
        self.current.read().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn replace(&self, router: Router) {
        let mut current = self.current.write().unwrap_or_else(PoisonError::into_inner);
        std::mem::replace(&mut *current, Arc::new(router)).end_streams();
    }
}

/// Settings that are only read at the start.
#[derive(Clone, PartialEq)]
pub struct FixedSettings {
    listen: SocketAddr,
    redirect_http: Option<SocketAddr>,
    max_connections: u16,
    tls: TlsMode,
    access_log: AccessLogOptions,
}

impl FixedSettings {
    pub fn of(config: &Config) -> Self {
        Self {
            listen: config.listen,
            redirect_http: config.redirect_http,
            max_connections: config.max_connections,
            tls: config.tls.clone(),
            access_log: config.access_log.clone(),
        }
    }

    /// Refuses private files that any site would offer for download.
    pub fn ensure_private(&self, router: &Router) -> anyhow::Result<()> {
        self.private_files().into_iter().try_for_each(|path| router.ensure_outside(path))
    }

    pub fn logs_to_file(&self) -> bool {
        self.access_log.file.is_some()
    }

    pub fn warn_about_passwords(&self, router: &Router) {
        if self.tls == TlsMode::Off && router.asks_for_passwords() {
            log::warning(format_args!("without TLS, passwords can be read by anyone on the network path"));
        }
    }

    fn private_files(&self) -> Vec<&Path> {
        let mut files: Vec<&PathBuf> = match &self.tls {
            TlsMode::Off => Vec::new(),
            // A certificate file may also contain the private key.
            TlsMode::Files(pairs) => pairs.iter().flat_map(|pair| [&pair.cert, &pair.key]).collect(),
            TlsMode::Acme(options) => vec![&options.cache],
        };
        files.extend(&self.access_log.file);
        files.into_iter().map(PathBuf::as_path).collect()
    }
}

/// Changes a server from outside while it runs.
pub struct Reloader {
    pub router: Arc<SharedRouter>,
    pub access_log: Arc<AccessLog>,
    pub running: FixedSettings,
}

impl Reloader {
    pub fn reopen_log(&self) {
        self.access_log.reopen();
    }

    #[cfg(windows)]
    pub fn reopen_moved_log(&self) {
        self.access_log.reopen_if_moved();
    }

    pub fn read_again(&self, settings: &Path) {
        match Settings::read(settings).and_then(|config| self.apply(config)) {
            Ok(()) => log::info(format_args!("read {} again", settings.display())),
            Err(error) => log::error(format_args!("keeping the current settings: {error:#}")),
        }
    }

    /// Replaces the sites, or changes nothing if the new ones cannot be used.
    pub fn apply(&self, config: Config) -> anyhow::Result<()> {
        let wanted = FixedSettings::of(&config);
        let router = Router::open(config.sites)?;
        wanted.ensure_private(&router)?;
        // The running server keeps using these, whatever the new settings say.
        self.running.ensure_private(&router)?;
        if wanted != self.running {
            log::warning(format_args!(
                "changes outside [[site]] take effect after a restart: addresses, certificates, limits and logs"
            ));
        }
        self.running.warn_about_passwords(&router);
        self.router.replace(router);
        Ok(())
    }
}
