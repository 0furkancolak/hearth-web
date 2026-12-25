//! What the operator asks for, written in a TOML file or given on the command line.

use std::{
    fs::File,
    io::Read,
    net::{Ipv4Addr, SocketAddr},
    num::NonZeroU16,
    path::{Path, PathBuf},
};

use anyhow::{Context, ensure};
use hyper::header::HeaderValue;
use rustls_acme::acme::{LETS_ENCRYPT_PRODUCTION_DIRECTORY, LETS_ENCRYPT_STAGING_DIRECTORY};
use serde::{Deserialize, Deserializer, de::Error};
use tokio_rustls::rustls::pki_types::DnsName;

use crate::{
    access_log::{AccessLogOptions, LogFormat},
    auth::AuthSettings,
    config::{
        AcmeOptions, CertificateFiles, CleanUrls, Config, Development, Directories, HiddenFiles,
        Precompressed, SiteConfig, SiteOptions, Timeouts, TlsMode, Welcome,
    },
    proxy::ProxyRule,
    rules::{HeaderRule, RedirectRule, RewriteRule},
};

const MAX_FILE_LENGTH: u64 = 1024 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    #[serde(default = "default_listen")]
    pub listen: SocketAddr,
    #[serde(default = "default_max_connections")]
    pub max_connections: NonZeroU16,
    pub redirect_http: Option<SocketAddr>,
    #[serde(default, rename = "certificate")]
    pub certificates: Vec<CertificateSettings>,
    pub acme: Option<AcmeSettings>,
    #[serde(default)]
    pub log: LogSettings,
    #[serde(rename = "site")]
    pub sites: Vec<SiteSettings>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CertificateSettings {
    pub cert: PathBuf,
    pub key: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AcmeSettings {
    pub domains: Vec<String>,
    pub cache: PathBuf,
    pub email: Option<String>,
    #[serde(default)]
    pub production: bool,
    pub directory: Option<String>,
    pub ca: Option<PathBuf>,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LogSettings {
    #[serde(default)]
    pub format: LogFormat,
    pub file: Option<PathBuf>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SiteSettings {
    /// Host names of this site; empty for the site that answers for every other name.
    #[serde(default)]
    pub hosts: Vec<String>,
    pub root: PathBuf,
    #[serde(default)]
    pub serve_hidden: bool,
    #[serde(default)]
    pub list: bool,
    #[serde(default)]
    pub clean_urls: bool,
    #[serde(default)]
    pub precompressed: bool,
    /// Make open pages reload when a file changes.
    #[serde(default)]
    pub reload: bool,
    pub fallback: Option<String>,
    #[serde(default = "default_cache_control", deserialize_with = "header_value")]
    pub cache_control: HeaderValue,
    #[serde(default, rename = "redirect")]
    pub redirects: Vec<RedirectRule>,
    #[serde(default, rename = "rewrite")]
    pub rewrites: Vec<RewriteRule>,
    #[serde(default, rename = "header")]
    pub headers: Vec<HeaderRule>,
    #[serde(default, rename = "proxy")]
    pub proxies: Vec<ProxyRule>,
    #[serde(default)]
    pub auth: Vec<AuthSettings>,
}

pub fn default_listen() -> SocketAddr {
    (Ipv4Addr::LOCALHOST, 8080).into()
}

fn default_max_connections() -> NonZeroU16 {
    const DEFAULT: NonZeroU16 = NonZeroU16::new(100).unwrap();
    DEFAULT
}

fn default_cache_control() -> HeaderValue {
    HeaderValue::from_static("no-cache")
}

fn header_value<'de, D: Deserializer<'de>>(deserializer: D) -> Result<HeaderValue, D::Error> {
    String::deserialize(deserializer)?.parse().map_err(D::Error::custom)
}

impl Settings {
    /// Reads a settings file. Relative paths in it are relative to the file itself.
    pub fn read(path: &Path) -> anyhow::Result<Config> {
        let text = read_limited(path).with_context(|| format!("cannot read {}", path.display()))?;
        let settings: Self =
            toml::from_str(&text).with_context(|| format!("invalid settings in {}", path.display()))?;
        let directory = path.parent().unwrap_or(Path::new(""));
        let config = settings.into_config(directory);
        let config = config.with_context(|| format!("invalid settings in {}", path.display()))?;
        Ok(Config { source: Some(path.to_owned()), ..config })
    }

    pub fn into_config(self, directory: &Path) -> anyhow::Result<Config> {
        ensure!(!self.sites.is_empty(), "at least one [[site]] is needed");
        let tls = tls_mode(self.certificates, self.acme, directory)?;
        ensure!(
            self.redirect_http.is_none() || !matches!(tls, TlsMode::Off),
            "--redirect-http needs --cert and --key or --acme-domain; \
             redirect_http in a settings file needs [[certificate]] or [acme]"
        );
        Ok(Config {
            source: None,
            listen: self.listen,
            sites: self
                .sites
                .into_iter()
                .map(|site| site.into_config(directory))
                .collect::<Result<_, _>>()?,
            tls,
            redirect_http: self.redirect_http,
            max_connections: self.max_connections.get(),
            access_log: AccessLogOptions {
                format: self.log.format,
                file: self.log.file.map(|file| directory.join(file)),
            },
            welcome: Welcome::default(),
            timeouts: Timeouts::default(),
        })
    }
}

fn read_limited(path: &Path) -> anyhow::Result<String> {
    let mut text = String::new();
    File::open(path)?.take(MAX_FILE_LENGTH + 1).read_to_string(&mut text)?;
    ensure!(text.len() as u64 <= MAX_FILE_LENGTH, "the file is larger than {MAX_FILE_LENGTH} bytes");
    Ok(text)
}

impl SiteSettings {
    pub fn new(root: PathBuf) -> Self {
        Self {
            hosts: Vec::new(),
            root,
            serve_hidden: false,
            list: false,
            clean_urls: false,
            precompressed: false,
            reload: false,
            fallback: None,
            cache_control: default_cache_control(),
            redirects: Vec::new(),
            rewrites: Vec::new(),
            headers: Vec::new(),
            proxies: Vec::new(),
            auth: Vec::new(),
        }
    }

    fn into_config(self, directory: &Path) -> anyhow::Result<SiteConfig> {
        for host in &self.hosts {
            DnsName::try_from(host.as_str()).with_context(|| format!("invalid host name {host:?}"))?;
        }
        Ok(SiteConfig {
            hosts: self.hosts,
            root: directory.join(self.root),
            files: SiteOptions {
                hidden_files: if self.serve_hidden { HiddenFiles::Serve } else { HiddenFiles::Refuse },
                directories: if self.list { Directories::List } else { Directories::IndexOnly },
                fallback: self.fallback,
                clean_urls: if self.clean_urls { CleanUrls::AddHtml } else { CleanUrls::Off },
                precompressed: if self.precompressed { Precompressed::Prefer } else { Precompressed::Ignore },
                cache_control: self.cache_control,
            },
            development: if self.reload { Development::LiveReload } else { Development::Off },
            redirects: self.redirects,
            rewrites: self.rewrites,
            headers: self.headers,
            proxies: self.proxies,
            auth: self
                .auth
                .into_iter()
                .map(|rule| AuthSettings { users: directory.join(rule.users), ..rule })
                .collect(),
        })
    }
}

fn tls_mode(
    certificates: Vec<CertificateSettings>,
    acme: Option<AcmeSettings>,
    directory: &Path,
) -> anyhow::Result<TlsMode> {
    ensure!(certificates.is_empty() || acme.is_none(), "certificate files and ACME cannot be combined");
    if let Some(acme) = acme {
        return acme.into_options(directory).map(TlsMode::Acme);
    }
    if certificates.is_empty() {
        return Ok(TlsMode::Off);
    }
    let resolve = |pair: CertificateSettings| CertificateFiles {
        cert: directory.join(pair.cert),
        key: directory.join(pair.key),
    };
    Ok(TlsMode::Files(certificates.into_iter().map(resolve).collect()))
}

impl AcmeSettings {
    fn into_options(self, directory: &Path) -> anyhow::Result<AcmeOptions> {
        ensure!(!self.domains.is_empty(), "ACME needs at least one domain");
        for domain in &self.domains {
            validate_domain(domain)?;
        }
        ensure!(
            !self.production || self.directory.is_none(),
            "choose either ACME production or a directory URL"
        );
        let directory_url = match self.directory {
            Some(url) => url,
            None if self.production => LETS_ENCRYPT_PRODUCTION_DIRECTORY.to_owned(),
            None => LETS_ENCRYPT_STAGING_DIRECTORY.to_owned(),
        };
        ensure!(directory_url.starts_with("https://"), "the ACME directory must be an https:// URL");
        Ok(AcmeOptions {
            domains: self.domains,
            email: self.email,
            cache: directory.join(self.cache),
            directory_url,
            directory_ca: self.ca.map(|ca| directory.join(ca)),
        })
    }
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
