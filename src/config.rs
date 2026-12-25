use std::{net::SocketAddr, path::PathBuf, time::Duration};

use hyper::header::HeaderValue;

use crate::{
    access_log::AccessLogOptions,
    auth::AuthSettings,
    proxy::ProxyRule,
    rules::{HeaderRule, RedirectRule, RewriteRule},
};

pub struct Config {
    /// The settings file this came from, if any.
    pub source: Option<PathBuf>,
    pub listen: SocketAddr,
    /// Chosen by host name.
    pub sites: Vec<SiteConfig>,
    pub tls: TlsMode,
    /// Plain HTTP address whose visitors are sent to HTTPS; needs a certificate.
    pub redirect_http: Option<SocketAddr>,
    /// Applies to each listening address on its own.
    pub max_connections: u16,
    pub access_log: AccessLogOptions,
    pub welcome: Welcome,
    pub timeouts: Timeouts,
}

/// Help for the person who starts the server.
#[derive(Clone, Copy, Default)]
pub struct Welcome {
    pub opens_browser: bool,
    pub shows_network_address: bool,
}

pub struct SiteConfig {
    /// Empty for the site that answers for every name no other site claims.
    pub hosts: Vec<String>,
    pub root: PathBuf,
    pub files: SiteOptions,
    pub development: Development,
    pub redirects: Vec<RedirectRule>,
    pub rewrites: Vec<RewriteRule>,
    pub headers: Vec<HeaderRule>,
    pub proxies: Vec<ProxyRule>,
    pub auth: Vec<AuthSettings>,
}

impl SiteConfig {
    /// A site for every host name with default options.
    pub fn new(root: PathBuf) -> Self {
        Self {
            hosts: Vec::new(),
            root,
            files: SiteOptions::default(),
            development: Development::Off,
            redirects: Vec::new(),
            rewrites: Vec::new(),
            headers: Vec::new(),
            proxies: Vec::new(),
            auth: Vec::new(),
        }
    }
}

pub struct SiteOptions {
    pub hidden_files: HiddenFiles,
    pub directories: Directories,
    /// File inside the root that answers for paths that do not exist.
    pub fallback: Option<String>,
    pub clean_urls: CleanUrls,
    pub precompressed: Precompressed,
    /// Sent with files, but not with errors, redirects, listings or the fallback.
    pub cache_control: HeaderValue,
}

impl Default for SiteOptions {
    fn default() -> Self {
        Self {
            hidden_files: HiddenFiles::Refuse,
            directories: Directories::IndexOnly,
            fallback: None,
            clean_urls: CleanUrls::Off,
            precompressed: Precompressed::Ignore,
            cache_control: HeaderValue::from_static("no-cache"),
        }
    }
}

/// Whether open pages reload when a file changes.
#[derive(Clone, Copy, PartialEq)]
pub enum Development {
    Off,
    LiveReload,
}

/// What to do with paths that contain a name starting with a dot, such as `.env` or `.git`.
#[derive(Clone, Copy, PartialEq)]
pub enum HiddenFiles {
    Refuse,
    Serve,
}

/// What to show for a directory without an index file.
#[derive(Clone, Copy, PartialEq)]
pub enum Directories {
    IndexOnly,
    List,
}

/// Whether `/about` finds `about.html`.
#[derive(Clone, Copy, PartialEq)]
pub enum CleanUrls {
    Off,
    AddHtml,
}

/// What `app.js.br`, `app.js.zst` and `app.js.gz` mean for `app.js`.
#[derive(Clone, Copy, PartialEq)]
pub enum Precompressed {
    Ignore,
    Prefer,
}

#[derive(Clone, PartialEq)]
pub enum TlsMode {
    Off,
    /// The first certificate that covers the requested name is used, or else the first one.
    Files(Vec<CertificateFiles>),
    Acme(AcmeOptions),
}

#[derive(Clone, PartialEq)]
pub struct CertificateFiles {
    pub cert: PathBuf,
    pub key: PathBuf,
}

#[derive(Clone, PartialEq)]
pub struct AcmeOptions {
    pub domains: Vec<String>,
    pub email: Option<String>,
    pub cache: PathBuf,
    pub directory_url: String,
    /// Extra PEM bundle that replaces the public roots when talking to the ACME directory.
    pub directory_ca: Option<PathBuf>,
}

#[derive(Clone)]
pub struct Timeouts {
    pub tls_handshake: Duration,
    /// Covers slow request heads and idle keep-alive connections.
    pub request_head: Duration,
    /// How long a client may stop reading a response or sending a request body.
    pub write_stall: Duration,
    pub upstream_connect: Duration,
    /// How long a proxied service may take to start its response, once it has the whole request.
    pub upstream_response: Duration,
    /// How long active responses may continue after a shutdown request.
    pub shutdown_grace: Duration,
}

impl Default for Timeouts {
    fn default() -> Self {
        Self {
            tls_handshake: Duration::from_secs(10),
            request_head: Duration::from_secs(15),
            write_stall: Duration::from_secs(30),
            upstream_connect: Duration::from_secs(5),
            upstream_response: Duration::from_secs(60),
            shutdown_grace: Duration::from_secs(5),
        }
    }
}
