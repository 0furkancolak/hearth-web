use std::{
    fs,
    io::{Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    sync::mpsc::{Receiver, channel},
    thread,
    time::Duration,
};

use hearth_web::config::Config;
use tempfile::TempDir;

use crate::{
    client::{PATIENCE, connect, exchange, get, request_text, send},
    server::{TestServer, config},
};

const SHORT: Duration = Duration::from_millis(300);

/// Answers every connection with the same bytes and reports the requests it received.
pub struct Upstream {
    pub address: SocketAddr,
    requests: Receiver<String>,
}

impl Upstream {
    pub fn answering(answer: &'static str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let (report, requests) = channel();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let request = read_request(&mut stream);
                // Either end may be gone when the test is over.
                let _ = report.send(request);
                let _ = stream.write_all(answer.as_bytes());
                if answer.starts_with("HTTP/1.1 101") {
                    echo(stream);
                }
            }
        });
        Self { address, requests }
    }

    pub fn request(&self) -> String {
        self.requests.recv_timeout(PATIENCE).expect("a request reached the service").to_lowercase()
    }
}

/// Reads the head and, if one is announced, the end of a chunked or `!`-terminated body.
fn read_request(stream: &mut TcpStream) -> String {
    let mut received = Vec::new();
    let mut buffer = [0; 1024];
    loop {
        let count = stream.read(&mut buffer).unwrap_or(0);
        received.extend_from_slice(&buffer[..count]);
        let text = String::from_utf8_lossy(&received);
        let has_body = text.to_lowercase().contains("content-length");
        let is_complete = if has_body { text.ends_with('!') } else { text.ends_with("\r\n\r\n") };
        if count == 0 || is_complete {
            return text.into_owned();
        }
    }
}

fn echo(mut stream: TcpStream) {
    let mut buffer = [0; 64];
    while let Ok(count @ 1..) = stream.read(&mut buffer) {
        stream.write_all(&buffer[..count]).unwrap();
    }
}

fn start(upstream: SocketAddr, adjust: impl FnOnce(&mut Config)) -> (TempDir, TestServer) {
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join("index.html"), "home").unwrap();
    let mut config = config(root.path());
    let rule = format!("path = '/api'\nto = 'http://{upstream}'\nstrip_prefix = true");
    config.sites[0].proxies = vec![toml::from_str(&rule).unwrap()];
    adjust(&mut config);
    (root, TestServer::start(config))
}

#[test]
fn forwards_requests_below_the_prefix_only() {
    let upstream = Upstream::answering(
        "HTTP/1.1 201 Created\r\nX-Service: yes\r\nConnection: x-gone\r\nX-Gone: 1\r\nContent-Length: 2\r\n\r\nok",
    );
    let (_root, server) = start(upstream.address, |_| {});
    assert_eq!(get(server.address, "/").text(), "home");

    let headers = [("Content-Length", "6"), ("X-Forwarded-For", "6.6.6.6"), ("X-Real-IP", "6.6.6.6")];
    let request = request_text("POST", "/api/users?id=1", &headers) + "hello!";
    let response = exchange(&mut connect(server.address), &request);
    assert_eq!((response.status, response.text().as_str()), (201, "ok"));
    assert_eq!(response.header("x-service"), Some("yes"));
    assert_eq!(response.header("x-gone"), None);

    let seen = upstream.request();
    assert!(seen.starts_with("post /users?id=1 http/1.1\r\n"), "{seen}");
    for expected in
        ["host: localhost\r\n", "x-forwarded-for: 127.0.0.1\r\n", "x-forwarded-proto: http\r\n", "hello!"]
    {
        assert!(seen.contains(expected), "{expected} in {seen}");
    }
    assert!(!seen.contains("6.6.6.6") && !seen.contains("connection: close"), "{seen}");
}

#[test]
fn paths_cannot_climb_out_of_the_prefix() {
    let upstream = Upstream::answering("HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n");
    let (_root, server) = start(upstream.address, |_| {});
    for target in ["/api/../admin", "/api/%2e%2e/admin", "/api/a%2fb", "/api/%00"] {
        assert_eq!(get(server.address, target).status, 400, "{target}");
    }
    assert!(upstream.requests.try_recv().is_err());
}

#[test]
fn unavailable_and_slow_services_give_clear_answers() {
    let closed = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    let (_root, server) = start(closed, |_| {});
    assert_eq!(get(server.address, "/api/").status, 502);

    let silent = TcpListener::bind("127.0.0.1:0").unwrap();
    let (_root, server) =
        start(silent.local_addr().unwrap(), |config| config.timeouts.upstream_response = SHORT);
    assert_eq!(get(server.address, "/api/").status, 504);

    let garbage = Upstream::answering("garbage\r\n\r\n");
    let (_root, server) = start(garbage.address, |_| {});
    assert_eq!(get(server.address, "/api/").status, 502);
}

const SWITCHING: &str =
    "HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\r\n";
const WEBSOCKET: &str = "GET /api/live HTTP/1.1\r\nHost: localhost\r\nConnection: keep-alive, Upgrade\r\n\
    Upgrade: websocket\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n";

fn open_websocket(server: &TestServer) -> TcpStream {
    let mut stream = connect(server.address);
    stream.write_all(WEBSOCKET.as_bytes()).unwrap();
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        stream.read_exact(&mut byte).unwrap();
        head.push(byte[0]);
    }
    let head = String::from_utf8(head).unwrap().to_lowercase();
    assert!(head.starts_with("http/1.1 101") && head.contains("upgrade: websocket"), "{head}");
    stream
}

#[test]
fn websockets_pass_in_both_directions_and_end_on_shutdown() {
    let upstream = Upstream::answering(SWITCHING);
    let (_root, server) = start(upstream.address, |_| {});
    let mut stream = open_websocket(&server);
    assert!(upstream.request().contains("sec-websocket-key: "));
    for message in [b"ping", b"pong"] {
        stream.write_all(message).unwrap();
        let mut echoed = [0; 4];
        stream.read_exact(&mut echoed).unwrap();
        assert_eq!(&echoed, message);
    }
    server.request_shutdown();
    assert_eq!(stream.read(&mut [0]).unwrap_or(0), 0);
    server.join();
}

#[test]
fn websockets_count_towards_the_connection_limit() {
    let upstream = Upstream::answering(SWITCHING);
    let (_root, server) = start(upstream.address, |config| config.max_connections = 1);
    let stream = open_websocket(&server);
    let mut waiting = connect(server.address);
    waiting.write_all(request_text("GET", "/", &[]).as_bytes()).unwrap();
    waiting.set_read_timeout(Some(SHORT)).unwrap();
    assert!(waiting.read(&mut [0]).is_err(), "answered although the only slot is taken");
    drop(stream);
    assert_eq!(get(server.address, "/").status, 200);
}

#[test]
fn an_unrequested_protocol_switch_is_refused() {
    let upstream = Upstream::answering(SWITCHING);
    let (_root, server) = start(upstream.address, |_| {});
    assert_eq!(send(server.address, "GET", "/api/", &[]).status, 502);
}
