use std::{
    fs,
    fs::File,
    io::{Read, Write},
    os::unix::fs::symlink,
    time::{Duration, SystemTime},
};

use async_compression::tokio::bufread::{BrotliDecoder, GzipDecoder, ZstdDecoder};
use tempfile::TempDir;
use tokio::io::{AsyncRead, AsyncReadExt};

use hearth_web::config::Precompressed;

use crate::{
    client::{Response, connect, get, request_text, send},
    server::{TestServer, config},
};

fn page() -> String {
    "<p>merhaba dünya</p>\n".repeat(5000)
}

fn site() -> TempDir {
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join("page.html"), page()).unwrap();
    fs::write(root.path().join("tiny.html"), "<p>").unwrap();
    fs::write(root.path().join("photo.png"), page()).unwrap();
    root
}

fn read_all(mut decoder: impl AsyncRead + Unpin) -> String {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let mut text = String::new();
    runtime.block_on(decoder.read_to_string(&mut text)).unwrap();
    text
}

#[test]
fn text_is_compressed_when_accepted() {
    let root = site();
    let server = TestServer::serving(root.path());
    let fetch = |accepted| send(server.address, "GET", "/page.html", &[("Accept-Encoding", accepted)]);

    let gzip = fetch("gzip");
    assert_eq!((gzip.status, gzip.header("content-encoding")), (200, Some("gzip")));
    assert_eq!(gzip.header("vary"), Some("Accept-Encoding"));
    assert_eq!(gzip.header("content-length"), None);
    assert!(gzip.body.len() < page().len() / 10);
    assert_eq!(read_all(GzipDecoder::new(gzip.body.as_slice())), page());

    let brotli = fetch("gzip, br");
    assert_eq!(brotli.header("content-encoding"), Some("br"));
    assert_eq!(read_all(BrotliDecoder::new(brotli.body.as_slice())), page());

    let zstd = fetch("gzip, zstd");
    assert_eq!(zstd.header("content-encoding"), Some("zstd"));
    assert_eq!(read_all(ZstdDecoder::new(zstd.body.as_slice())), page());

    let plain = fetch("gzip;q=0, br;q=0");
    assert_eq!((plain.header("content-encoding"), plain.header("vary")), (None, Some("Accept-Encoding")));
    assert_eq!(plain.body, page().as_bytes());
}

#[test]
fn images_and_tiny_files_are_sent_as_they_are() {
    let root = site();
    let server = TestServer::serving(root.path());
    for target in ["/photo.png", "/tiny.html"] {
        let response = send(server.address, "GET", target, &[("Accept-Encoding", "gzip, br")]);
        assert_eq!((response.header("content-encoding"), response.header("vary")), (None, None), "{target}");
    }
}

#[test]
fn each_encoding_has_its_own_etag() {
    let root = site();
    let server = TestServer::serving(root.path());
    let plain = get(server.address, "/page.html").header("etag").unwrap().to_owned();
    let fetch = |encoding, etag: &str| {
        let headers = [("Accept-Encoding", encoding), ("If-None-Match", etag)];
        send(server.address, "GET", "/page.html", &headers)
    };
    let gzip = fetch("gzip", "\"none\"").header("etag").unwrap().to_owned();
    let brotli = fetch("br", "\"none\"").header("etag").unwrap().to_owned();
    assert!(plain != gzip && gzip != brotli && plain != brotli);

    let unchanged = fetch("gzip", &gzip);
    assert_eq!((unchanged.status, unchanged.header("etag")), (304, Some(gzip.as_str())));
    assert_eq!(unchanged.header("vary"), Some("Accept-Encoding"));
    assert_eq!(fetch("br", &gzip).status, 200);
    assert_eq!(fetch("identity", &gzip).status, 200);
}

#[test]
fn ranges_address_the_uncompressed_file() {
    let root = site();
    let server = TestServer::serving(root.path());
    let headers = [("Accept-Encoding", "gzip"), ("Range", "bytes=3-9")];
    let part = send(server.address, "GET", "/page.html", &headers);
    assert_eq!((part.status, part.body.as_slice()), (206, b"merhaba".as_slice()));
    assert_eq!((part.header("content-encoding"), part.header("vary")), (None, Some("Accept-Encoding")));

    let compressed = send(server.address, "GET", "/page.html", &[("Accept-Encoding", "gzip")]);
    let etag = compressed.header("etag").unwrap();
    let resumed = [("Accept-Encoding", "gzip"), ("Range", "bytes=3-9"), ("If-Range", etag)];
    assert_eq!(send(server.address, "GET", "/page.html", &resumed).status, 200);
}

#[test]
fn head_describes_the_compressed_response() {
    let root = site();
    let server = TestServer::serving(root.path());
    let headers = [("Accept-Encoding", "gzip")];
    let head = send(server.address, "HEAD", "/page.html", &headers);
    let full = send(server.address, "GET", "/page.html", &headers);
    assert_eq!((head.status, head.body.len()), (200, 0));
    for name in ["content-encoding", "etag", "vary", "content-type", "content-length"] {
        assert_eq!(head.header(name), full.header(name), "{name}");
    }
}

#[test]
fn a_file_truncated_while_compressing_is_not_passed_off_as_complete() {
    const LENGTH: u64 = 4 * 1024 * 1024 * 1024;
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("huge.txt");
    File::create(&path).unwrap().set_len(LENGTH).unwrap();
    let server = TestServer::serving(root.path());
    let mut stream = connect(server.address);
    stream.write_all(request_text("GET", "/huge.txt", &[("Accept-Encoding", "gzip")]).as_bytes()).unwrap();
    let mut raw = vec![0];
    stream.read_exact(&mut raw).unwrap();
    File::options().write(true).open(&path).unwrap().set_len(0).unwrap();
    let _ = stream.read_to_end(&mut raw);
    assert!(!raw.ends_with(Response::LAST_CHUNK));
}

#[test]
fn stored_copies_are_sent_only_when_current_and_accepted() {
    let parent = tempfile::tempdir().unwrap();
    let root = parent.path().join("site");
    fs::create_dir(&root).unwrap();
    for name in ["app.wasm", "app.wasm.gz", "app.wasm.br", "old.js", "leak.js", "plain.js"] {
        fs::write(root.join(name), name).unwrap();
    }
    File::create(root.join("old.js.gz"))
        .unwrap()
        .set_modified(SystemTime::now() - Duration::from_secs(60))
        .unwrap();
    fs::write(parent.path().join("secret"), "secret").unwrap();
    symlink("../secret", root.join("leak.js.gz")).unwrap();

    let mut config = config(&root);
    config.sites[0].files.precompressed = Precompressed::Prefer;
    let server = TestServer::start(config);
    let cases = [
        ("/app.wasm", "gzip, br", Some("br"), "app.wasm.br"),
        ("/app.wasm", "gzip", Some("gzip"), "app.wasm.gz"),
        ("/app.wasm", "zstd", None, "app.wasm"),
        ("/old.js", "gzip", None, "old.js"),
        ("/leak.js", "gzip", None, "leak.js"),
        ("/app.wasm.br", "br", None, "app.wasm.br"),
    ];
    for (target, accepted, encoding, body) in cases {
        let response = send(server.address, "GET", target, &[("Accept-Encoding", accepted)]);
        assert_eq!((response.header("content-encoding"), response.text().as_str()), (encoding, body));
    }
    let copy = send(server.address, "GET", "/app.wasm", &[("Accept-Encoding", "br")]);
    assert_eq!(copy.header("content-type"), Some("application/wasm"));
    assert_eq!((copy.header("vary"), copy.header("content-length")), (Some("Accept-Encoding"), Some("11")));
    assert_eq!(get(server.address, "/app.wasm").header("vary"), Some("Accept-Encoding"));
    assert_eq!(get(server.address, "/plain.js").header("vary"), None);
    let part = [("Accept-Encoding", "br"), ("Range", "bytes=0-2")];
    assert_eq!(send(server.address, "GET", "/app.wasm", &part).text(), "app");

    let ignoring = TestServer::serving(&root);
    let response = send(ignoring.address, "GET", "/app.wasm", &[("Accept-Encoding", "br")]);
    assert_eq!(response.text(), "app.wasm");
}
