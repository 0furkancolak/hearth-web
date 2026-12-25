use std::{
    path::{Path, PathBuf},
    sync::{Arc, PoisonError, RwLock},
    time::Duration,
};

use anyhow::Context;
use tokio_rustls::rustls::{
    client::verify_server_name,
    pki_types::{PrivateKeyDer, ServerName, pem::PemObject},
    server::{ClientHello, ParsedCertificate, ResolvesServerCert},
    sign::CertifiedKey,
};

use crate::{
    config::CertificateFiles,
    log,
    tls::{crypto_provider, read_certificates},
};

/// How often the files are read again. They are tiny, so comparing their content is cheap
/// and works with every way of replacing them, including symlinks and restored timestamps.
const CHECK_INTERVAL: Duration = Duration::from_secs(2);

/// A certificate that follows its files on disk.
#[derive(Debug)]
struct FileCertificate {
    cert: PathBuf,
    key: PathBuf,
    current: RwLock<Arc<CertifiedKey>>,
}

impl FileCertificate {
    fn load(cert: PathBuf, key: PathBuf) -> anyhow::Result<Self> {
        let current = RwLock::new(Arc::new(read_pair(&cert, &key)?));
        Ok(Self { cert, key, current })
    }

    fn covers(&self, host: &ServerName) -> bool {
        let current = self.current();
        let certificate = current.end_entity_cert().and_then(ParsedCertificate::try_from);
        certificate.is_ok_and(|certificate| verify_server_name(&certificate, host).is_ok())
    }

    fn reload(&self) -> anyhow::Result<()> {
        let loaded = read_pair(&self.cert, &self.key)?;
        if loaded.cert != self.current().cert {
            *self.current.write().unwrap_or_else(PoisonError::into_inner) = Arc::new(loaded);
            log::info(format_args!("loaded the new certificate from {}", self.cert.display()));
        }
        Ok(())
    }

    fn current(&self) -> Arc<CertifiedKey> {
        self.current.read().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

/// All configured certificates; at least one.
#[derive(Debug)]
pub struct CertificateStore {
    certificates: Vec<FileCertificate>,
}

impl CertificateStore {
    pub fn load(files: Vec<CertificateFiles>) -> anyhow::Result<Self> {
        let load = |files: CertificateFiles| FileCertificate::load(files.cert, files.key);
        Ok(Self { certificates: files.into_iter().map(load).collect::<Result<_, _>>()? })
    }

    pub fn covers(&self, host: &ServerName) -> bool {
        self.certificates.iter().any(|certificate| certificate.covers(host))
    }

    /// Follows the files for as long as it is polled.
    pub async fn watch(self: Arc<Self>) {
        let mut last_problems = Vec::new();
        loop {
            tokio::time::sleep(CHECK_INTERVAL).await;
            let store = self.clone();
            let Ok(problems) = tokio::task::spawn_blocking(move || store.reload()).await else {
                continue;
            };
            // A lasting problem is reported once rather than at every check.
            for problem in problems.iter().filter(|problem| !last_problems.contains(*problem)) {
                log::error(format_args!("{problem}; keeping the current certificate"));
            }
            last_problems = problems;
        }
    }

    fn reload(&self) -> Vec<String> {
        let outcomes = self.certificates.iter().map(FileCertificate::reload);
        outcomes.filter_map(Result::err).map(|error| format!("{error:#}")).collect()
    }
}

impl ResolvesServerCert for CertificateStore {
    fn resolve(&self, hello: ClientHello) -> Option<Arc<CertifiedKey>> {
        let name = hello.server_name().and_then(|name| ServerName::try_from(name).ok());
        let covering =
            name.and_then(|name| self.certificates.iter().find(|certificate| certificate.covers(&name)));
        covering.or(self.certificates.first()).map(FileCertificate::current)
    }
}

/// Fails when the key does not belong to the certificate, as happens halfway through a renewal.
fn read_pair(cert: &Path, key: &Path) -> anyhow::Result<CertifiedKey> {
    let chain = read_certificates(cert)?;
    let key_der = PrivateKeyDer::from_pem_file(key)
        .with_context(|| format!("cannot read private key {}", key.display()))?;
    CertifiedKey::from_der(chain, key_der, &crypto_provider())
        .context("certificate and private key cannot be used together")
}
