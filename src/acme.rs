use std::{fs::DirBuilder, io, os::unix::fs::DirBuilderExt, path::Path, sync::Arc};

use anyhow::Context;
use futures_util::StreamExt;
use rustls_acme::{AcmeConfig, AcmeState, CertEventOk, EventOk, acme::ACME_TLS_ALPN_NAME, caches::DirCache};
use tokio_rustls::rustls::{ClientConfig, RootCertStore, ServerConfig};

use crate::{
    config::AcmeOptions,
    log,
    tls::{HTTP_ALPN, crypto_provider, read_certificates},
};

const OWNER_ONLY: u32 = 0o700;

pub type State = AcmeState<io::Error, io::Error>;

pub fn create_cache_directory(path: &Path) -> anyhow::Result<()> {
    DirBuilder::new()
        .recursive(true)
        .mode(OWNER_ONLY)
        .create(path)
        .with_context(|| format!("cannot create ACME cache {}", path.display()))
}

/// Prepares certificate management. No request is made until [`drive`] runs.
pub fn prepare(options: &AcmeOptions) -> anyhow::Result<(State, ServerConfig)> {
    let mut config = AcmeConfig::new_with_provider(&options.domains, crypto_provider())
        .directory(&options.directory_url)
        .contact(options.email.iter().map(|email| format!("mailto:{email}")))
        .cache(DirCache::new(options.cache.clone()));
    if let Some(ca) = &options.directory_ca {
        config = config.client_tls_config(Arc::new(client_trusting(ca)?));
    }
    let state = config.state();
    let server = server_config(&state)?;
    Ok((state, server))
}

/// One configuration serves both visitors and TLS-ALPN-01 validation: the resolver
/// picks the challenge certificate when the client offers only the ACME protocol.
fn server_config(state: &State) -> anyhow::Result<ServerConfig> {
    let mut config = ServerConfig::builder_with_provider(crypto_provider())
        .with_safe_default_protocol_versions()?
        .with_no_client_auth()
        .with_cert_resolver(state.resolver());
    config.alpn_protocols = vec![HTTP_ALPN.to_vec(), ACME_TLS_ALPN_NAME.to_vec()];
    Ok(config)
}

fn client_trusting(ca: &Path) -> anyhow::Result<ClientConfig> {
    let mut roots = RootCertStore::empty();
    for certificate in read_certificates(ca)? {
        roots.add(certificate).with_context(|| format!("unusable root in {}", ca.display()))?;
    }
    Ok(ClientConfig::builder_with_provider(crypto_provider())
        .with_safe_default_protocol_versions()?
        .with_root_certificates(roots)
        .with_no_client_auth())
}

/// Orders, renews and retries certificates for as long as it is polled.
pub async fn drive(mut state: State) {
    while let Some(event) = state.next().await {
        match event {
            Ok(event) => log::info(format_args!("acme: {}", describe(&event))),
            Err(error) => log::error(format_args!("acme: {error}")),
        }
    }
}

fn describe(event: &EventOk) -> &'static str {
    match event {
        EventOk::AccountCacheStore => "account key saved",
        EventOk::Cert(_, CertEventOk::DeployedCachedCert) => "using cached certificate",
        EventOk::Cert(_, CertEventOk::DeployedNewCert) => "new certificate in use",
        EventOk::Cert(_, CertEventOk::CacheStore) => "certificate saved",
    }
}
