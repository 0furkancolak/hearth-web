use std::{
    net::{Ipv4Addr, SocketAddr},
    num::NonZeroU16,
    path::{Path, PathBuf},
};

use clap::{Parser, Subcommand};
use clap_complete::Shell;
use hyper::header::HeaderValue;

use crate::{
    access_log::LogFormat,
    config::{Config, Welcome},
    settings::{AcmeSettings, CertificateSettings, LogSettings, Settings, SiteSettings},
};

/// Serve a directory over HTTP or HTTPS.
#[derive(Parser)]
#[command(version, args_conflicts_with_subcommands = true)]
pub struct Args {
    #[command(subcommand)]
    pub command: Option<Command>,

    /// Directory to serve
    #[arg(default_value = ".")]
    root: PathBuf,

    /// Read everything from a TOML file instead of the options below
    #[arg(long, value_name = "FILE", exclusive = true)]
    pub config: Option<PathBuf>,

    /// Address and port to listen on
    #[arg(long, value_name = "IP:PORT", default_value = "127.0.0.1:8080", value_parser = parse_listen_address)]
    listen: SocketAddr,

    /// Listen on all network interfaces, with the port of --listen, and show the address as a QR code
    #[arg(long)]
    lan: bool,

    /// Open the site in the browser
    #[arg(long)]
    open: bool,

    /// Connections served at the same time per listening address; further clients wait
    #[arg(long, value_name = "COUNT", default_value = "100")]
    max_connections: NonZeroU16,

    /// Also serve files and directories whose name starts with a dot, such as .env and .git
    #[arg(long)]
    serve_hidden: bool,

    /// Show the contents of directories that have no index.html
    #[arg(long)]
    list: bool,

    /// Let /about find about.html
    #[arg(long)]
    clean_urls: bool,

    /// Send FILE.br, FILE.zst or FILE.gz instead of compressing FILE, unless they are older than it
    #[arg(long)]
    precompressed: bool,

    /// Reload open pages when a file changes, for development
    #[arg(long)]
    reload: bool,

    /// File in ROOT to answer with when a path does not exist, for single-page applications
    #[arg(long, value_name = "FILE")]
    fallback: Option<String>,

    /// Cache-Control header sent with files
    #[arg(long, value_name = "VALUE", default_value = "no-cache")]
    cache_control: HeaderValue,

    /// Form of the line that is written for every request
    #[arg(long, value_enum, value_name = "FORMAT", default_value_t)]
    log_format: LogFormat,

    /// Append these lines to a file outside ROOT instead of printing them
    #[arg(long, value_name = "FILE")]
    access_log: Option<PathBuf>,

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

#[derive(Subcommand)]
pub enum Command {
    /// Ask for a password and print the line for a [[site.auth]] users file
    HashPassword {
        /// Name the visitor has to enter
        name: String,
    },
    /// Check a settings file and everything it refers to without serving it
    Check { file: PathBuf },
    /// Print a completion script for a shell
    Completions { shell: Shell },
}

impl Args {
    pub fn into_config(self) -> anyhow::Result<Config> {
        match &self.config {
            Some(file) => Settings::read(file),
            None => {
                let welcome = Welcome { opens_browser: self.open, shows_network_address: self.lan };
                let config = self.into_settings().into_config(Path::new(""))?;
                Ok(Config { welcome, ..config })
            }
        }
    }

    fn into_settings(self) -> Settings {
        let certificates = self.cert.zip(self.key).map(|(cert, key)| CertificateSettings { cert, key });
        let acme = self.acme_cache.map(|cache| AcmeSettings {
            domains: self.acme_domain,
            cache,
            email: self.acme_email,
            production: self.acme_production,
            directory: self.acme_directory,
            ca: self.acme_ca,
        });
        let site = SiteSettings {
            serve_hidden: self.serve_hidden,
            list: self.list,
            clean_urls: self.clean_urls,
            precompressed: self.precompressed,
            reload: self.reload,
            fallback: self.fallback,
            cache_control: self.cache_control,
            ..SiteSettings::new(self.root)
        };
        Settings {
            listen: if self.lan { (Ipv4Addr::UNSPECIFIED, self.listen.port()).into() } else { self.listen },
            max_connections: self.max_connections,
            redirect_http: self.redirect_http,
            certificates: certificates.into_iter().collect(),
            acme,
            log: LogSettings { format: self.log_format, file: self.access_log },
            sites: vec![site],
        }
    }
}

fn parse_listen_address(text: &str) -> Result<SocketAddr, &'static str> {
    text.parse().map_err(|_| "expected IP:PORT, for example 127.0.0.1:8080")
}

#[cfg(test)]
mod tests;
