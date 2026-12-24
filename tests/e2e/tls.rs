use std::{fs, io::Write, net::SocketAddr, path::PathBuf, sync::Arc, time::Duration};

use hearth_web::{config::TlsMode, server::Server};
use rcgen::{CertifiedKey, generate_simple_self_signed};
use tempfile::TempDir;
use tokio_rustls::rustls::{
    ClientConfig, ClientConnection, RootCertStore, StreamOwned,
    crypto::aws_lc_rs,
    pki_types::{CertificateDer, pem::PemObject},
};

use crate::{
    client::{Response, connect, exchange, request_text},
    server::{TestServer, config},
};

/// A site plus a self-signed certificate kept next to it, outside the root.
struct Fixture {
    directory: TempDir,
    certificate: String,
}

impl Fixture {
    fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let CertifiedKey { cert, signing_key } =
            generate_simple_self_signed(["localhost".to_owned()]).unwrap();
        let fixture = Self { directory, certificate: cert.pem() };
        fs::create_dir(fixture.path("site")).unwrap();
        fs::write(fixture.path("site/index.html"), "secure").unwrap();
        fs::write(fixture.path("cert.pem"), cert.pem()).unwrap();
        fs::write(fixture.path("key.pem"), signing_key.serialize_pem()).unwrap();
        fixture
    }

    fn path(&self, name: &str) -> PathBuf {
        self.directory.path().join(name)
    }

    fn config(&self, cert: &str, key: &str) -> hearth_web::config::Config {
        let mut config = config(&self.path("site"));
        config.tls = TlsMode::Files { cert: self.path(cert), key: self.path(key) };
        config
    }
}

pub fn get_over_tls(address: SocketAddr, target: &str, trusted_pem: &str) -> Response {
    let mut roots = RootCertStore::empty();
    roots.add(CertificateDer::from_pem_slice(trusted_pem.as_bytes()).unwrap()).unwrap();
    let config = ClientConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let session = ClientConnection::new(Arc::new(config), "localhost".try_into().unwrap()).unwrap();
    let mut stream = StreamOwned::new(session, connect(address));
    exchange(&mut stream, &request_text("GET", target, &[]))
}

#[test]
fn serves_https_from_certificate_files() {
    let fixture = Fixture::new();
    let server = TestServer::start(fixture.config("cert.pem", "key.pem"));
    let response = get_over_tls(server.address, "/", &fixture.certificate);
    assert_eq!((response.status, response.body.as_slice()), (200, b"secure".as_slice()));
}

#[test]
fn failed_and_silent_handshakes_do_not_block_others() {
    let fixture = Fixture::new();
    let mut config = fixture.config("cert.pem", "key.pem");
    config.timeouts.tls_handshake = Duration::from_millis(300);
    config.max_connections = 1;
    let server = TestServer::start(config);
    let _silent = connect(server.address);
    let mut plain = connect(server.address);
    plain.write_all(request_text("GET", "/", &[]).as_bytes()).unwrap();
    assert_eq!(get_over_tls(server.address, "/", &fixture.certificate).status, 200);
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
