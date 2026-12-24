use std::{io::BufRead, net::SocketAddr};

use crate::{
    client::{Response, connect, exchange},
    process::{ServerProcess, run_to_end},
    tls::Fixture,
};

struct RedirectingServer {
    https: ServerProcess,
    http: SocketAddr,
    _files: Fixture,
}

impl RedirectingServer {
    fn start() -> Self {
        let files = Fixture::new();
        let (cert, key) = (files.path("cert.pem"), files.path("key.pem"));
        let arguments = [
            "--cert",
            cert.to_str().unwrap(),
            "--key",
            key.to_str().unwrap(),
            "--redirect-http",
            "127.0.0.1:0",
        ];
        let mut https = ServerProcess::start(&files.path("site"), "127.0.0.1:0", &arguments);
        let mut line = String::new();
        https.stdout.as_mut().unwrap().read_line(&mut line).unwrap();
        let http = line.split("http://").nth(1).unwrap().split(' ').next().unwrap().parse().unwrap();
        Self { https, http, _files: files }
    }

    fn request(&self, method: &str, target: &str, host: &str) -> Response {
        let text = format!("{method} {target} HTTP/1.1\r\n{host}Connection: close\r\n\r\n");
        exchange(&mut connect(self.http), &text)
    }
}

#[test]
fn plain_http_is_sent_to_https() {
    let server = RedirectingServer::start();
    let port = server.https.address.port();
    for host in ["Host: localhost\r\n", "Host: LOCALHOST:80\r\n"] {
        let response = server.request("GET", "/a%20b?x=1", host);
        assert_eq!(response.status, 301);
        let location = response.header("location").unwrap().to_ascii_lowercase();
        assert_eq!(location, format!("https://localhost:{port}/a%20b?x=1"));
    }
    let double_slash = server.request("GET", "//evil.test/x", "Host: localhost\r\n");
    assert_eq!(
        double_slash.header("location"),
        Some(format!("https://localhost:{port}//evil.test/x").as_str())
    );
}

#[test]
fn only_hosts_in_the_certificate_are_redirected() {
    let server = RedirectingServer::start();
    let hosts = [
        "Host: evil.test\r\n",
        "Host: localhost.evil.test\r\n",
        "Host: localhost@evil.test\r\n",
        "Host: \r\n",
        "",
    ];
    for host in hosts {
        let response = server.request("GET", "/", host);
        assert!(matches!(response.status, 400 | 421), "{host:?} got {}", response.status);
        assert_eq!(response.header("location"), None, "{host:?}");
    }
    let absolute = server.request("GET", "http://evil.test/", "Host: localhost\r\n");
    assert_eq!(absolute.header("location"), None);
    assert_eq!(server.request("POST", "/", "Host: localhost\r\n").status, 405);
}

#[test]
fn redirecting_requires_https() {
    let root = tempfile::tempdir().unwrap();
    let output = run_to_end(root.path(), &["--redirect-http", "127.0.0.1:0"]);
    assert_ne!(output.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&output.stderr).contains("--redirect-http needs"));
}
