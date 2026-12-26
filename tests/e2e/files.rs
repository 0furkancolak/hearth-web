use std::fs;
#[cfg(unix)]
use std::{path::Path, process::Command};

use hearth_web::config::HiddenFiles;
use tempfile::TempDir;

use crate::{
    client::{get, send},
    links::symlink,
    server::{TestServer, config},
};

const TEXT: &str = "0123456789";

fn site() -> TempDir {
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join("index.html"), "<h1>home</h1>").unwrap();
    fs::write(root.path().join("digits.txt"), TEXT).unwrap();
    fs::write(root.path().join("empty.txt"), "").unwrap();
    fs::create_dir(root.path().join("docs")).unwrap();
    fs::write(root.path().join("docs/index.html"), "docs").unwrap();
    fs::create_dir(root.path().join("no-index")).unwrap();
    root
}

#[cfg(unix)]
fn make_fifo(path: &Path) {
    assert!(Command::new("mkfifo").arg(path).status().unwrap().success());
}

#[test]
fn serves_files_with_type_length_and_validators() {
    let root = site();
    let server = TestServer::serving(root.path());
    let response = get(server.address, "/digits.txt?v=1");
    assert_eq!(response.status, 200);
    assert_eq!(response.body, TEXT.as_bytes());
    assert_eq!(response.header("content-type"), Some("text/plain; charset=utf-8"));
    assert_eq!(response.header("content-length"), Some("10"));
    assert_eq!(response.header("accept-ranges"), Some("bytes"));
    assert_eq!(response.header("x-content-type-options"), Some("nosniff"));
    assert!(response.header("etag").is_some());
    assert!(response.header("last-modified").is_some());
}

#[test]
fn serves_large_files_intact() {
    let root = site();
    let content: Vec<u8> = (0..3_000_000_u32).map(|n| (n % 251) as u8).collect();
    fs::write(root.path().join("large.bin"), &content).unwrap();
    let server = TestServer::serving(root.path());
    assert!(get(server.address, "/large.bin").body == content);
    let part = send(server.address, "GET", "/large.bin", &[("Range", "bytes=1000000-2000000")]);
    assert!(part.body == content[1_000_000..=2_000_000]);
}

#[test]
fn serves_index_files_and_redirects_to_the_slash() {
    let root = site();
    let server = TestServer::serving(root.path());
    assert_eq!(get(server.address, "/").body, b"<h1>home</h1>");
    assert_eq!(get(server.address, "/docs/").body, b"docs");
    let redirect = get(server.address, "/docs?a=b");
    assert_eq!((redirect.status, redirect.header("location")), (301, Some("/docs/?a=b")));
    assert_eq!(get(server.address, "//docs").header("location"), Some("/docs/"));
}

#[test]
fn head_sends_headers_only() {
    let root = site();
    let server = TestServer::serving(root.path());
    let response = send(server.address, "HEAD", "/digits.txt", &[("Range", "bytes=0-1")]);
    assert_eq!((response.status, response.header("content-length")), (200, Some("10")));
    assert!(response.body.is_empty());
}

#[test]
fn missing_paths_are_not_found() {
    let root = site();
    #[cfg(unix)]
    make_fifo(&root.path().join("fifo"));
    let long_name = format!("/{}", "a".repeat(5000));
    let server = TestServer::serving(root.path());
    for target in ["/missing", "/no-index/", "/digits.txt/", "/digits.txt/x", "/fifo", &long_name] {
        assert_eq!(get(server.address, target).status, 404, "{:.40}", target);
    }
}

#[test]
fn other_methods_are_rejected() {
    let root = site();
    let server = TestServer::serving(root.path());
    for method in ["POST", "PUT", "DELETE", "OPTIONS"] {
        let response = send(server.address, method, "/digits.txt", &[]);
        assert_eq!((response.status, response.header("allow")), (405, Some("GET, HEAD")), "{method}");
    }
}

#[test]
fn paths_and_symlinks_cannot_leave_the_root() {
    let parent = tempfile::tempdir().unwrap();
    let root = parent.path().join("site");
    fs::create_dir(&root).unwrap();
    fs::write(parent.path().join("secret.txt"), "secret").unwrap();
    symlink("../secret.txt", root.join("link"));
    symlink(parent.path(), root.join("up"));
    let server = TestServer::serving(&root);
    for target in
        ["/../secret.txt", "/%2e%2e/secret.txt", "/..%2fsecret.txt", "/%2e%2e%2fsecret.txt", "/a%00"]
    {
        assert_eq!(get(server.address, target).status, 400, "{target}");
    }
    for target in ["/link", "/up/secret.txt"] {
        assert_eq!(get(server.address, target).status, 403, "{target}");
    }
}

#[test]
fn unchanged_files_are_not_sent_again() {
    let root = site();
    let server = TestServer::serving(root.path());
    let first = get(server.address, "/digits.txt");
    let etag = first.header("etag").unwrap();
    let date = first.header("last-modified").unwrap();
    for condition in [("If-None-Match", etag), ("If-Modified-Since", date)] {
        let response = send(server.address, "GET", "/digits.txt", &[condition]);
        assert_eq!((response.status, response.header("etag")), (304, Some(etag)));
        assert!(response.body.is_empty());
    }

    fs::write(root.path().join("digits.txt"), "changed").unwrap();
    let response = send(server.address, "GET", "/digits.txt", &[("If-None-Match", etag)]);
    assert_eq!((response.status, response.body.as_slice()), (200, b"changed".as_slice()));
}

#[test]
fn serves_byte_ranges() {
    let root = site();
    let server = TestServer::serving(root.path());
    let cases = [
        ("bytes=2-4", 206, "234", Some("bytes 2-4/10")),
        ("bytes=7-", 206, "789", Some("bytes 7-9/10")),
        ("bytes=-2", 206, "89", Some("bytes 8-9/10")),
        ("bytes=0-1,4-5", 200, TEXT, None),
        ("nonsense", 200, TEXT, None),
    ];
    for (range, status, body, content_range) in cases {
        let response = send(server.address, "GET", "/digits.txt", &[("Range", range)]);
        assert_eq!(response.status, status, "{range}");
        assert_eq!(response.body, body.as_bytes(), "{range}");
        assert_eq!(response.header("content-range"), content_range, "{range}");
        assert_eq!(response.header("content-length"), Some(body.len().to_string().as_str()), "{range}");
    }
}

#[test]
fn reports_ranges_outside_the_file() {
    let root = site();
    let server = TestServer::serving(root.path());
    let past_end = send(server.address, "GET", "/digits.txt", &[("Range", "bytes=10-")]);
    assert_eq!((past_end.status, past_end.header("content-range")), (416, Some("bytes */10")));
    let empty = send(server.address, "GET", "/empty.txt", &[("Range", "bytes=0-")]);
    assert_eq!((empty.status, empty.header("content-range")), (416, Some("bytes */0")));
}

#[test]
fn stale_if_range_sends_the_whole_file() {
    let root = site();
    let server = TestServer::serving(root.path());
    let etag = get(server.address, "/digits.txt").header("etag").unwrap().to_owned();
    let status_with = |validator: &str| {
        send(server.address, "GET", "/digits.txt", &[("Range", "bytes=0-1"), ("If-Range", validator)]).status
    };
    assert_eq!(status_with(&etag), 206);
    assert_eq!(status_with("\"old\""), 200);
}

#[test]
fn hidden_files_need_an_explicit_option() {
    let root = site();
    for directory in [".git", ".well-known"] {
        fs::create_dir(root.path().join(directory)).unwrap();
        fs::write(root.path().join(directory).join("config"), directory).unwrap();
    }
    fs::write(root.path().join(".env"), "SECRET").unwrap();
    let hidden = ["/.env", "/%2eenv", "/.git/config", "/%2Egit/config", "//.git/config"];

    let server = TestServer::serving(root.path());
    for target in hidden.into_iter().chain(["/.git", "/.git/"]) {
        assert_eq!(get(server.address, target).status, 404, "{target}");
    }
    assert_eq!(get(server.address, "/.well-known/config").status, 200);

    let mut config = config(root.path());
    config.sites[0].files.hidden_files = HiddenFiles::Serve;
    let server = TestServer::start(config);
    for target in hidden {
        assert_eq!(get(server.address, target).status, 200, "{target}");
    }
}

/// Each of these would open a file under a name that the other checks do not know.
#[test]
#[cfg(windows)]
fn other_spellings_of_windows_are_missing() {
    let root = site();
    fs::create_dir(root.path().join(".git")).unwrap();
    fs::write(root.path().join(".git/config"), "SECRET").unwrap();
    let server = TestServer::serving(root.path());
    let absolute = root.path().join("digits.txt").to_str().unwrap().replace('\\', "%5C");
    let targets = [
        "/digits.txt::$DATA",
        "/digits.txt.",
        "/digits.txt%20",
        "/docs%5Cindex.html",
        "/..%5Csecret.txt",
        "/docs::$INDEX_ALLOCATION/",
        "/GIT~1/config",
        "/NUL",
        "/CON",
        &format!("/{absolute}"),
    ];
    for target in targets {
        assert_eq!(get(server.address, target).status, 404, "{target}");
    }
    assert_eq!(get(server.address, "/DIGITS.TXT").text(), TEXT);
}

#[test]
fn browsers_must_revalidate_every_response() {
    let root = site();
    let server = TestServer::serving(root.path());
    let etag = get(server.address, "/digits.txt").header("etag").unwrap().to_owned();
    let cases = [
        ("/digits.txt", ("Accept", "*/*"), 200),
        ("/digits.txt", ("Range", "bytes=0-1"), 206),
        ("/digits.txt", ("If-None-Match", etag.as_str()), 304),
        ("/docs", ("Accept", "*/*"), 301),
        ("/missing", ("Accept", "*/*"), 404),
    ];
    for (target, header, status) in cases {
        let response = send(server.address, "GET", target, &[header]);
        assert_eq!(
            (response.status, response.header("cache-control")),
            (status, Some("no-cache")),
            "{target}"
        );
    }
}
