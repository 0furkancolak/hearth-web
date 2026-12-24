use std::{net::SocketAddr, path::PathBuf, time::Duration};

pub struct Config {
    pub root: PathBuf,
    pub listen: SocketAddr,
    pub tls: TlsMode,
    pub hidden_files: HiddenFiles,
    pub max_connections: u16,
    pub timeouts: Timeouts,
}

/// What to do with paths that contain a name starting with a dot, such as `.env` or `.git`.
#[derive(Clone, Copy, PartialEq)]
pub enum HiddenFiles {
    Refuse,
    Serve,
}

pub enum TlsMode {
    Off,
    Files { cert: PathBuf, key: PathBuf },
    Acme(AcmeOptions),
}

pub struct AcmeOptions {
    pub domains: Vec<String>,
    pub email: Option<String>,
    pub cache: PathBuf,
    pub directory_url: String,
    /// Extra PEM bundle that replaces the public roots when talking to the ACME directory.
    pub directory_ca: Option<PathBuf>,
}

pub struct Timeouts {
    pub tls_handshake: Duration,
    /// Covers slow request heads and idle keep-alive connections.
    pub request_head: Duration,
    /// How long a client may refuse to read before its connection is dropped.
    pub write_stall: Duration,
    /// How long active responses may continue after a shutdown request.
    pub shutdown_grace: Duration,
}

impl Default for Timeouts {
    fn default() -> Self {
        Self {
            tls_handshake: Duration::from_secs(10),
            request_head: Duration::from_secs(15),
            write_stall: Duration::from_secs(30),
            shutdown_grace: Duration::from_secs(5),
        }
    }
}
