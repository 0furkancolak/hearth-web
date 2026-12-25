use std::{
    fs::{self, File},
    io::{Read, Write},
    net::TcpStream,
    path::Path,
    time::{Duration, Instant},
};

use hearth_web::config::Config;
use tempfile::TempDir;

use crate::{
    client::{PATIENCE, Response, connect, exchange, get, request_text},
    server::{TestServer, config},
};

const SHORT: Duration = Duration::from_millis(300);
/// Far more than the socket buffers of both ends can hold.
const HUGE: u64 = 256 * 1024 * 1024;

fn site_with_huge_file() -> TempDir {
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join("small.txt"), "small").unwrap();
    File::create(root.path().join("huge.bin")).unwrap().set_len(HUGE).unwrap();
    root
}

fn start_with(root: &Path, adjust: impl FnOnce(&mut Config)) -> TestServer {
    let mut config = config(root);
    adjust(&mut config);
    TestServer::start(config)
}

fn start_huge_download(server: &TestServer) -> TcpStream {
    let mut stream = connect(server.address);
    stream.write_all(request_text("GET", "/huge.bin", &[]).as_bytes()).unwrap();
    let mut first_byte = [0];
    stream.read_exact(&mut first_byte).unwrap();
    stream
}

/// Reads until the server closes or resets the connection and returns the number of bytes.
fn drain(stream: &mut TcpStream) -> u64 {
    let mut buffer = vec![0; 1024 * 1024];
    let mut total = 0;
    while let Ok(count @ 1..) = stream.read(&mut buffer) {
        total += count as u64;
    }
    total
}

#[test]
fn malformed_and_oversized_requests_are_rejected() {
    let root = site_with_huge_file();
    let server = TestServer::serving(root.path());
    assert_eq!(exchange(&mut connect(server.address), "not http at all\r\n\r\n").status, 400);
    let oversized = request_text("GET", "/small.txt", &[("X-Filler", &"a".repeat(15 * 1024))]);
    assert_eq!(exchange(&mut connect(server.address), &oversized).status, 200);

    // The server may reset the connection because it leaves most of this unread.
    let endless = request_text("GET", "/small.txt", &[("X-Filler", &"a".repeat(200 * 1024))]);
    let mut stream = connect(server.address);
    let _ = stream.write_all(endless.as_bytes());
    let mut raw = Vec::new();
    let _ = stream.read_to_end(&mut raw);
    assert!(raw.is_empty() || Response::parse(&raw).status == 431);

    assert_eq!(get(server.address, "/small.txt").status, 200);
}

#[test]
fn slow_request_heads_time_out() {
    let root = site_with_huge_file();
    let server = start_with(root.path(), |config| config.timeouts.request_head = SHORT);
    let mut stream = connect(server.address);
    stream.write_all(b"GET / HTTP/1.1\r\nHost:").unwrap();
    let started = Instant::now();
    drain(&mut stream);
    assert!(started.elapsed() < PATIENCE);
}

#[test]
fn idle_keep_alive_connections_time_out() {
    let root = site_with_huge_file();
    let server = start_with(root.path(), |config| config.timeouts.request_head = SHORT);
    let mut stream = connect(server.address);
    stream.write_all(b"GET /small.txt HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
    let started = Instant::now();
    assert!(drain(&mut stream) > 0);
    assert!(started.elapsed() < PATIENCE);
}

#[test]
fn clients_that_stop_reading_are_dropped() {
    let root = site_with_huge_file();
    let server = start_with(root.path(), |config| config.timeouts.write_stall = SHORT);
    let mut stream = start_huge_download(&server);
    std::thread::sleep(SHORT * 4);
    assert!(drain(&mut stream) < HUGE);
}

#[test]
fn slow_but_reading_clients_are_kept() {
    let root = tempfile::tempdir().unwrap();
    const LENGTH: u64 = 32 * 1024 * 1024;
    File::create(root.path().join("huge.bin")).unwrap().set_len(LENGTH).unwrap();
    let server = start_with(root.path(), |config| {
        config.timeouts.request_head = SHORT;
        config.timeouts.write_stall = SHORT * 4;
    });
    let mut stream = start_huge_download(&server);
    let mut buffer = vec![0; 1024 * 1024];
    let started = Instant::now();
    while started.elapsed() < SHORT * 6 {
        stream.read_exact(&mut buffer).unwrap();
        std::thread::sleep(SHORT / 3);
    }
    assert!(drain(&mut stream) > 0);
}

#[test]
fn abandoned_downloads_leave_the_server_healthy() {
    let root = site_with_huge_file();
    let server = start_with(root.path(), |config| config.max_connections = 1);
    drop(start_huge_download(&server));
    // With a single slot this answers only if the abandoned connection was released.
    assert_eq!(get(server.address, "/small.txt").status, 200);
}

#[test]
fn a_file_truncated_while_sending_ends_the_connection() {
    let root = site_with_huge_file();
    let server = TestServer::serving(root.path());
    let mut stream = start_huge_download(&server);
    File::options().write(true).open(root.path().join("huge.bin")).unwrap().set_len(0).unwrap();
    assert!(drain(&mut stream) < HUGE);
    assert_eq!(get(server.address, "/small.txt").status, 200);
}

#[test]
fn clients_beyond_the_limit_wait_for_a_slot() {
    let root = site_with_huge_file();
    let server = start_with(root.path(), |config| config.max_connections = 1);
    let occupant = connect(server.address);
    let mut waiting = connect(server.address);
    waiting.write_all(request_text("GET", "/small.txt", &[]).as_bytes()).unwrap();
    waiting.set_read_timeout(Some(SHORT)).unwrap();
    assert!(waiting.read(&mut [0]).is_err(), "answered although the only slot is taken");

    drop(occupant);
    waiting.set_read_timeout(Some(PATIENCE)).unwrap();
    let mut raw = Vec::new();
    waiting.read_to_end(&mut raw).unwrap();
    assert_eq!(Response::parse(&raw).status, 200);
}

#[test]
fn shutdown_finishes_active_downloads_and_closes_idle_connections() {
    let root = tempfile::tempdir().unwrap();
    const LENGTH: u64 = 32 * 1024 * 1024;
    File::create(root.path().join("huge.bin")).unwrap().set_len(LENGTH).unwrap();
    let server = TestServer::serving(root.path());
    let mut idle = connect(server.address);
    let mut download = start_huge_download(&server);
    server.request_shutdown();
    assert!(drain(&mut download) > LENGTH, "head and body should arrive completely");
    drain(&mut idle);
    server.join();
}

#[test]
fn shutdown_aborts_stuck_clients_after_the_grace_period() {
    let root = site_with_huge_file();
    let server = start_with(root.path(), |config| config.timeouts.shutdown_grace = SHORT);
    let _stuck = start_huge_download(&server);
    let started = Instant::now();
    server.join();
    assert!(started.elapsed() < Duration::from_secs(5));
}
