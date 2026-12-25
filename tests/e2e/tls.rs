use std::{
    fs,
    io::Write,
    net::{SocketAddr, TcpStream},
    path::PathBuf,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use hearth_web::{
    config::{CertificateFiles, TlsMode},
    server::Server,
};
use rcgen::{CertifiedKey, generate_simple_self_signed};
use tempfile::TempDir;
use tokio_rustls::rustls::{
    ClientConfig, ClientConnection, RootCertStore, StreamOwned,
    crypto::aws_lc_rs,
    pki_types::{CertificateDer, pem::PemObject},
};

use crate::{
    client::{PATIENCE, Response, connect, exchange, request_text},
    process::ServerProcess,
    server::{TestServer, config},
};

/// A site plus a self-signed certificate kept next to it, outside the root.
pub struct Fixture {
    directory: TempDir,
    pub certificate: String,
}

impl Fixture {
    pub fn new() -> Self {
        Self::for_host("localhost")
    }

    pub fn for_host(host: &str) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let CertifiedKey { cert, signing_key } = generate_simple_self_signed([host.to_owned()]).unwrap();
        let fixture = Self { directory, certificate: cert.pem() };
        fs::create_dir(fixture.path("site")).unwrap();
        fs::write(fixture.path("site/index.html"), "secure").unwrap();
        fs::write(fixture.path("cert.pem"), cert.pem()).unwrap();
        fs::write(fixture.path("key.pem"), signing_key.serialize_pem()).unwrap();
        fixture
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.directory.path().join(name)
    }

    pub fn secure_config(&self) -> hearth_web::config::Config {
        self.config("cert.pem", "key.pem")
    }

    fn config(&self, cert: &str, key: &str) -> hearth_web::config::Config {
        let mut config = config(&self.path("site"));
        config.tls = TlsMode::Files(vec![CertificateFiles { cert: self.path(cert), key: self.path(key) }]);
        config
    }
}

pub fn get_over_tls(address: SocketAddr, host: &str, target: &str, trusted_pem: &str) -> Response {
    exchange(&mut open_tls(address, host, trusted_pem), &request_text("GET", target, &[]))
}

pub type ClientStream = StreamOwned<ClientConnection, TcpStream>;

pub fn open_tls(address: SocketAddr, host: &str, trusted_pem: &str) -> ClientStream {
    let config = client_config(trusted_pem);
    let session = ClientConnection::new(Arc::new(config), host.to_owned().try_into().unwrap()).unwrap();
    StreamOwned::new(session, connect(address))
}

pub fn client_config(trusted_pem: &str) -> ClientConfig {
    let mut roots = RootCertStore::empty();
    roots.add(CertificateDer::from_pem_slice(trusted_pem.as_bytes()).unwrap()).unwrap();
    ClientConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth()
}

#[test]
fn serves_https_from_certificate_files() {
    let fixture = Fixture::new();
    let server = TestServer::start(fixture.secure_config());
    let response = get_over_tls(server.address, "localhost", "/", &fixture.certificate);
    assert_eq!((response.status, response.body.as_slice()), (200, b"secure".as_slice()));
}

#[test]
fn failed_and_silent_handshakes_do_not_block_others() {
    let fixture = Fixture::new();
    let mut config = fixture.secure_config();
    config.timeouts.tls_handshake = Duration::from_millis(300);
    config.max_connections = 1;
    let server = TestServer::start(config);
    let _silent = connect(server.address);
    let mut plain = connect(server.address);
    plain.write_all(request_text("GET", "/", &[]).as_bytes()).unwrap();
    assert_eq!(get_over_tls(server.address, "localhost", "/", &fixture.certificate).status, 200);
}

#[test]
fn unusable_certificate_files_stop_the_start() {
    let fixture = Fixture::new();
    let other = Fixture::new();
    fs::write(fixture.path("garbage.pem"), "garbage").unwrap();
    fs::copy(other.path("key.pem"), fixture.path("other-key.pem")).unwrap();
    fs::copy(fixture.path("key.pem"), fixture.path("site/key.pem")).unwrap();
    let combined = fs::read_to_string(fixture.path("key.pem")).unwrap() + &fixture.certificate;
    fs::write(fixture.path("site/combined.pem"), combined).unwrap();
    let rejected = [
        ("missing.pem", "key.pem"),
        ("garbage.pem", "key.pem"),
        ("cert.pem", "garbage.pem"),
        ("cert.pem", "other-key.pem"),
        ("cert.pem", "site/key.pem"),
        ("site/combined.pem", "key.pem"),
    ];
    let runtime = tokio::runtime::Runtime::new().unwrap();
    for (cert, key) in rejected {
        let outcome = runtime.block_on(Server::bind(fixture.config(cert, key)));
        assert!(outcome.is_err(), "{cert} with {key} should be rejected");
    }
}

/// Whether a new connection gets exactly this certificate.
fn presents(address: SocketAddr, certificate: &str) -> bool {
    let mut stream = open_tls(address, "localhost", certificate);
    stream.write_all(request_text("GET", "/", &[]).as_bytes()).is_ok()
}

fn wait_until(what: &str, condition: impl Fn() -> bool) {
    let deadline = Instant::now() + PATIENCE;
    while !condition() {
        assert!(Instant::now() < deadline, "timed out waiting until {what}");
        thread::sleep(Duration::from_millis(100));
    }
}

#[test]
fn renewed_certificate_files_are_loaded_and_broken_ones_ignored() {
    let (fixture, renewed) = (Fixture::new(), Fixture::new());
    let paths = ["cert.pem", "key.pem"].map(|name| fixture.path(name));
    let arguments = ["--cert", paths[0].to_str().unwrap(), "--key", paths[1].to_str().unwrap()];
    let server = ServerProcess::start(&fixture.path("site"), "127.0.0.1:0", &arguments);
    let address = server.address;
    assert!(presents(address, &fixture.certificate));

    fs::write(&paths[0], "garbage").unwrap();
    server.wait_for_error("keeping the current certificate");
    assert!(presents(address, &fixture.certificate));

    fs::copy(renewed.path("cert.pem"), &paths[0]).unwrap();
    fs::copy(renewed.path("key.pem"), &paths[1]).unwrap();
    wait_until("the new certificate is used", || presents(address, &renewed.certificate));
    assert!(!presents(address, &fixture.certificate));
}
