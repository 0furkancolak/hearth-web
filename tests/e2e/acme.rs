use std::{
    fs,
    io::{BufRead, Read, Write},
    net::{SocketAddr, TcpListener},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use rcgen::generate_simple_self_signed;
use tempfile::TempDir;
use tokio_rustls::rustls::{
    ServerConfig, ServerConnection, StreamOwned, crypto::aws_lc_rs, pki_types::PrivateKeyDer,
};

use crate::{
    client::PATIENCE,
    process::ServerProcess,
    tls::{get_over_tls, open_tls},
};

/// Directories for a run that uses an ACME server on this machine only.
struct Fixture {
    directory: TempDir,
}

impl Fixture {
    fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        fs::create_dir(directory.path().join("site")).unwrap();
        fs::write(directory.path().join("site/index.html"), "secure").unwrap();
        Self { directory }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.directory.path().join(name)
    }

    fn start(&self, listen: SocketAddr, directory_url: &str) -> ServerProcess {
        let (cache, ca) = (self.path("cache"), self.path("ca.pem"));
        let arguments = [
            "--acme-domain",
            "localhost",
            "--acme-cache",
            cache.to_str().unwrap(),
            "--acme-directory",
            directory_url,
            "--acme-ca",
            ca.to_str().unwrap(),
        ];
        ServerProcess::start(&self.path("site"), &listen.to_string(), &arguments)
    }
}

fn free_address() -> SocketAddr {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap()
}

/// An HTTPS server that answers every request with status 500.
fn start_broken_acme_server(fixture: &Fixture) -> SocketAddr {
    let certified = generate_simple_self_signed(["localhost".to_owned()]).unwrap();
    fs::write(fixture.path("ca.pem"), certified.cert.pem()).unwrap();
    let key = PrivateKeyDer::try_from(certified.signing_key.serialize_der()).unwrap();
    let config = ServerConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![certified.cert.der().clone()], key)
        .unwrap();
    let config = Arc::new(config);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    thread::spawn(move || {
        for tcp in listener.incoming() {
            let session = ServerConnection::new(config.clone()).unwrap();
            let mut stream = StreamOwned::new(session, tcp.unwrap());
            let _ = stream.read(&mut [0; 4096]);
            let _ =
                stream.write_all(b"HTTP/1.1 500 Broken\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        }
    });
    address
}

#[test]
fn a_failing_acme_server_is_reported_and_does_not_block_shutdown() {
    let fixture = Fixture::new();
    let acme = start_broken_acme_server(&fixture);
    let url = format!("https://localhost:{}/dir", acme.port());
    let mut server = fixture.start("127.0.0.1:0".parse().unwrap(), &url);
    thread::sleep(Duration::from_millis(500));
    server.signal(libc::SIGTERM);
    assert!(server.wait().success());
    let errors = server.stderr();
    assert!(errors.contains("error: acme:") && errors.contains("500"), "{errors}");
    let cache_mode = fs::metadata(fixture.path("cache")).unwrap().permissions().mode();
    assert_eq!(cache_mode & 0o777, 0o700);
}

const NINETY_DAYS: Duration = Duration::from_secs(90 * 24 * 60 * 60);

/// Pebble, Let's Encrypt's test server, killed when dropped.
struct Pebble {
    process: Child,
    directory: SocketAddr,
    management: SocketAddr,
}

impl Pebble {
    /// `validation` is where Pebble looks for the TLS-ALPN-01 challenge.
    fn start(fixture: &Fixture, validation: SocketAddr, validity: Duration) -> Self {
        let (directory, management) = (free_address(), free_address());
        let certified = generate_simple_self_signed(["localhost".to_owned()]).unwrap();
        fs::write(fixture.path("ca.pem"), certified.cert.pem()).unwrap();
        fs::write(fixture.path("pebble-key.pem"), certified.signing_key.serialize_pem()).unwrap();
        let config = pebble_config(fixture.directory.path(), directory, management, validation, validity);
        fs::write(fixture.path("pebble.json"), config).unwrap();
        let binary = std::env::var("PEBBLE").expect("PEBBLE must name the pebble binary");
        let process = Command::new(binary)
            .arg("-config")
            .arg(fixture.path("pebble.json"))
            .env("PEBBLE_VA_NOSLEEP", "1")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let pebble = Self { process, directory, management };
        pebble.wait_until_ready();
        pebble
    }

    fn wait_until_ready(&self) {
        let deadline = Instant::now() + PATIENCE;
        while std::net::TcpStream::connect(self.management).is_err()
            || std::net::TcpStream::connect(self.directory).is_err()
        {
            assert!(Instant::now() < deadline, "pebble did not start");
            thread::sleep(Duration::from_millis(50));
        }
    }

    /// The root that signs the issued certificates, which Pebble creates anew at every start.
    fn issuing_root(&self, fixture: &Fixture) -> String {
        let trusted = fs::read_to_string(fixture.path("ca.pem")).unwrap();
        get_over_tls(self.management, "localhost", "/roots/0", &trusted).text()
    }

    fn url(&self) -> String {
        format!("https://localhost:{}/dir", self.directory.port())
    }
}

impl Drop for Pebble {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

fn pebble_config(
    files: &Path,
    directory: SocketAddr,
    management: SocketAddr,
    validation: SocketAddr,
    validity: Duration,
) -> String {
    let files = files.display();
    let (tls_port, validity) = (validation.port(), validity.as_secs());
    format!(
        r#"{{"pebble": {{
            "listenAddress": "{directory}",
            "managementListenAddress": "{management}",
            "certificate": "{files}/ca.pem",
            "privateKey": "{files}/pebble-key.pem",
            "httpPort": {tls_port},
            "tlsPort": {tls_port},
            "retryAfter": {{"authz": 1, "order": 1}},
            "keyAlgorithm": "ecdsa",
            "profiles": {{"default": {{"description": "default", "validityPeriod": {validity}}}}}
        }}}}"#
    )
}

fn wait_for_log(server: &mut ServerProcess, wanted: &str) {
    let mut line = String::new();
    while !line.contains(wanted) {
        line.clear();
        assert_ne!(
            server.stdout.as_mut().unwrap().read_line(&mut line).unwrap(),
            0,
            "log ended before {wanted:?}"
        );
    }
}

#[test]
#[ignore = "needs a Pebble binary named by the PEBBLE variable"]
fn obtains_and_reuses_a_certificate_from_pebble() {
    let fixture = Fixture::new();
    let listen = free_address();
    let pebble = Pebble::start(&fixture, listen, NINETY_DAYS);
    let root = pebble.issuing_root(&fixture);

    let mut server = fixture.start(listen, &pebble.url());
    wait_for_log(&mut server, "acme: certificate saved");
    assert_eq!(get_over_tls(server.address, "localhost", "/", &root).body, b"secure");
    server.signal(libc::SIGTERM);
    assert!(server.wait().success());

    let mut restarted = fixture.start(listen, &pebble.url());
    wait_for_log(&mut restarted, "acme: using cached certificate");
    assert_eq!(get_over_tls(restarted.address, "localhost", "/", &root).body, b"secure");
}

fn served_certificate(address: SocketAddr, root: &str) -> Vec<u8> {
    let mut stream = open_tls(address, "localhost", root);
    stream.conn.complete_io(&mut stream.sock).unwrap();
    stream.conn.peer_certificates().unwrap()[0].to_vec()
}

#[test]
#[ignore = "needs a Pebble binary named by the PEBBLE variable"]
fn renews_a_short_lived_certificate_without_a_restart() {
    let fixture = Fixture::new();
    let listen = free_address();
    // The library renews short-lived certificates after half of their lifetime.
    let pebble = Pebble::start(&fixture, listen, Duration::from_secs(20));
    let root = pebble.issuing_root(&fixture);

    let mut server = fixture.start(listen, &pebble.url());
    wait_for_log(&mut server, "acme: new certificate in use");
    let first = served_certificate(server.address, &root);
    wait_for_log(&mut server, "acme: new certificate in use");
    let renewed = served_certificate(server.address, &root);
    assert!(first != renewed);
    assert_eq!(get_over_tls(server.address, "localhost", "/", &root).body, b"secure");
}
