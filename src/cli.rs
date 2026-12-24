use std::{net::SocketAddr, path::PathBuf};

use anyhow::{Context, ensure};
use clap::{Parser, value_parser};
use hyper::header::HeaderValue;
use rustls_acme::acme::{LETS_ENCRYPT_PRODUCTION_DIRECTORY, LETS_ENCRYPT_STAGING_DIRECTORY};
use tokio_rustls::rustls::pki_types::DnsName;

use crate::config::{AcmeOptions, Config, Directories, HiddenFiles, SiteOptions, Timeouts, TlsMode};

/// Serve a directory over HTTP or HTTPS.
#[derive(Parser)]
#[command(version)]
pub struct Args {
    /// Directory to serve
    #[arg(default_value = ".")]
    root: PathBuf,

    /// Address and port to listen on
    #[arg(long, value_name = "IP:PORT", default_value = "127.0.0.1:8080", value_parser = parse_listen_address)]
    listen: SocketAddr,

    /// Connections served at the same time per listening address; further clients wait
    #[arg(long, value_name = "COUNT", default_value = "100", value_parser = value_parser!(u16).range(1..))]
    max_connections: u16,

    /// Also serve files and directories whose name starts with a dot, such as .env and .git
    #[arg(long)]
    serve_hidden: bool,

    /// Show the contents of directories that have no index.html
    #[arg(long)]
    list: bool,

    /// File in ROOT to answer with when a path does not exist, for single-page applications
    #[arg(long, value_name = "FILE")]
    fallback: Option<String>,

    /// Cache-Control header sent with files
    #[arg(long, value_name = "VALUE", default_value = "no-cache")]
    cache_control: HeaderValue,

    /// Also listen here for plain HTTP and redirect visitors to HTTPS
    #[arg(long, value_name = "IP:PORT", value_parser = parse_listen_address)]
    redirect_http: Option<SocketAddr>,

    /// PEM certificate chain; enables HTTPS
    #[arg(long, value_name = "FILE", requires = "key", conflicts_with = "acme_domain")]
    cert: Option<PathBuf>,

    /// PEM private key for --cert
    #[arg(long, value_name = "FILE", requires = "cert")]
    key: Option<PathBuf>,

    /// Obtain a certificate for this domain through ACME (repeatable). Accepts the CA's terms of service
    #[arg(long, value_name = "DOMAIN", requires = "acme_cache")]
    acme_domain: Vec<String>,

    /// Directory that keeps the ACME account key and certificates; must be outside ROOT
    #[arg(long, value_name = "DIR", requires = "acme_domain")]
    acme_cache: Option<PathBuf>,

    /// Contact address sent to the ACME server
    #[arg(long, value_name = "EMAIL", requires = "acme_domain")]
    acme_email: Option<String>,

    /// Use Let's Encrypt production instead of staging
    #[arg(long, requires = "acme_domain", conflicts_with = "acme_directory")]
    acme_production: bool,

    /// Use another ACME directory instead of Let's Encrypt staging
    #[arg(long, value_name = "URL", requires = "acme_domain")]
    acme_directory: Option<String>,

    /// PEM roots to trust for the ACME directory, for a private CA
    #[arg(long, value_name = "FILE", requires = "acme_domain")]
    acme_ca: Option<PathBuf>,
}

impl Args {
    pub fn into_config(self) -> anyhow::Result<Config> {
        let tls = self.tls_mode()?;
        ensure!(
            self.redirect_http.is_none() || !matches!(tls, TlsMode::Off),
            "--redirect-http needs --cert and --key or --acme-domain"
        );
        Ok(Config {
            site: self.site_options(),
            root: self.root,
            listen: self.listen,
            max_connections: self.max_connections,
            redirect_http: self.redirect_http,
            timeouts: Timeouts::default(),
            tls,
        })
    }

    fn site_options(&self) -> SiteOptions {
        SiteOptions {
            hidden_files: if self.serve_hidden { HiddenFiles::Serve } else { HiddenFiles::Refuse },
            directories: if self.list { Directories::List } else { Directories::IndexOnly },
            fallback: self.fallback.clone(),
            cache_control: self.cache_control.clone(),
        }
    }

    fn tls_mode(&self) -> anyhow::Result<TlsMode> {
        if let (Some(cert), Some(key)) = (self.cert.clone(), self.key.clone()) {
            return Ok(TlsMode::Files { cert, key });
        }
        if self.acme_domain.is_empty() {
            return Ok(TlsMode::Off);
        }
        self.acme_options().map(TlsMode::Acme)
    }

    fn acme_options(&self) -> anyhow::Result<AcmeOptions> {
        for domain in &self.acme_domain {
            validate_domain(domain)?;
        }
        let directory_url = match &self.acme_directory {
            Some(url) => url.clone(),
            None if self.acme_production => LETS_ENCRYPT_PRODUCTION_DIRECTORY.to_owned(),
            None => LETS_ENCRYPT_STAGING_DIRECTORY.to_owned(),
        };
        ensure!(directory_url.starts_with("https://"), "--acme-directory must be an https:// URL");
        Ok(AcmeOptions {
            domains: self.acme_domain.clone(),
            email: self.acme_email.clone(),
            cache: self.acme_cache.clone().context("--acme-cache is required with --acme-domain")?,
            directory_url,
            directory_ca: self.acme_ca.clone(),
        })
    }
}

fn parse_listen_address(text: &str) -> Result<SocketAddr, &'static str> {
    text.parse().map_err(|_| "expected IP:PORT, for example 127.0.0.1:8080")
}

fn validate_domain(domain: &str) -> anyhow::Result<()> {
    ensure!(
        !domain.starts_with('*'),
        "wildcard domain {domain:?} needs a DNS challenge, which is not supported"
    );
    DnsName::try_from(domain).with_context(|| format!("invalid domain {domain:?}"))?;
    Ok(())
}

#[cfg(test)]
mod tests;
