use std::{fs, fs::File, io::Read, io::Write};

use async_compression::tokio::bufread::{BrotliDecoder, GzipDecoder};
use tempfile::TempDir;
use tokio::io::{AsyncRead, AsyncReadExt};

use crate::{
    client::{Response, connect, get, request_text, send},
    server::TestServer,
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
