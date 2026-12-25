use std::{
    fs,
    io::{BufRead, BufReader, Write},
    net::{SocketAddr, TcpStream},
    os::unix::fs::symlink,
    path::Path,
    time::{Duration, Instant},
};

use hearth_web::config::{Development, Directories};
use tempfile::TempDir;

use crate::{
    client::{connect, get, request_text, send},
    server::{TestServer, config},
};

const SCRIPT: &str = "/.well-known/hearth-web/reload.js";
const CHANGES: &str = "/.well-known/hearth-web/changes";

fn site() -> TempDir {
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join("index.html"), "<!doctype html><p>home</p>").unwrap();
    fs::write(root.path().join("style.css"), "p {}").unwrap();
    fs::write(root.path().join(".env"), "SECRET=1").unwrap();
    root
}

fn start(root: &Path) -> TestServer {
    let mut config = config(root);
    config.sites[0].development = Development::LiveReload;
    config.sites[0].files.directories = Directories::List;
    config.sites[0].files.cache_control = "max-age=3600".parse().unwrap();
    TestServer::start(config)
}

struct Events(BufReader<TcpStream>);

impl Events {
    fn open(address: SocketAddr) -> Self {
        let mut stream = connect(address);
        stream.write_all(request_text("GET", CHANGES, &[]).as_bytes()).unwrap();
        Self(BufReader::new(stream))
    }

    /// The next announced state, or `None` when the stream ends.
    fn next(&mut self) -> Option<String> {
        loop {
            let mut line = String::new();
            if self.0.read_line(&mut line).unwrap() == 0 {
                return None;
            }
            if let Some(state) = line.strip_prefix("data: ") {
                return Some(state.trim().to_owned());
            }
        }
    }
}

#[test]
fn pages_carry_the_script_and_nothing_is_cached() {
    let root = site();
    fs::write(root.path().join("404.html"), "gone").unwrap();
    fs::create_dir(root.path().join("docs")).unwrap();
    let server = start(root.path());
    for (target, status) in [("/", 200), ("/missing", 404), ("/docs/", 200)] {
        let page = get(server.address, target);
        assert_eq!(page.status, status);
        assert!(page.text().contains(&format!("<script src=\"{SCRIPT}\"")), "{target}");
        assert_eq!(page.header("etag"), None);
    }
    let head = send(server.address, "HEAD", "/", &[]);
    assert_eq!(head.header("content-length"), get(server.address, "/").header("content-length"));
    let style = get(server.address, "/style.css");
    assert_eq!((style.text().as_str(), style.header("cache-control")), ("p {}", Some("no-cache")));
    assert!(get(server.address, SCRIPT).text().contains(CHANGES));

    let plain = TestServer::serving(root.path());
    assert!(!get(plain.address, "/").text().contains("<script"));
    assert_eq!(get(plain.address, CHANGES).status, 404);
}

#[test]
fn changes_of_visible_files_are_announced() {
    let root = site();
    fs::create_dir(root.path().join("docs")).unwrap();
    symlink("..", root.path().join("docs/circle")).unwrap();
    let server = start(root.path());
    let mut events = Events::open(server.address);
    let first = events.next().unwrap();

    // The state after both changes is the one without the hidden file.
    fs::write(root.path().join(".env"), "SECRET=2, much longer").unwrap();
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(Events::open(server.address).next().unwrap(), first);

    fs::write(root.path().join("docs/new.txt"), "new").unwrap();
    assert_ne!(events.next().unwrap(), first);
    fs::remove_file(root.path().join("docs/new.txt")).unwrap();
    while events.next().unwrap() != first {}
}

#[test]
fn open_pages_do_not_delay_the_shutdown() {
    let root = site();
    let server = start(root.path());
    let mut events = Events::open(server.address);
    events.next().unwrap();
    let started = Instant::now();
    server.request_shutdown();
    while events.next().is_some() {}
    server.join();
    assert!(started.elapsed() < Duration::from_secs(3));
}
