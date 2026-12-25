use std::{fs, os::unix::fs::symlink};

use crate::{
    client::{get, send},
    process::{ServerProcess, run_to_end},
};

const LOOPBACK: &str = "127.0.0.1:0";

#[test]
fn missing_pages_use_the_custom_404_page() {
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join("404.html"), "nothing here").unwrap();
    fs::write(root.path().join(".env"), "SECRET").unwrap();
    let server = ServerProcess::start(root.path(), LOOPBACK, &[]);
    for target in ["/missing", "/.env", "/"] {
        let response = send(server.address, "GET", target, &[("Range", "bytes=0-1"), ("If-None-Match", "*")]);
        assert_eq!(
            (response.status, response.body.as_slice()),
            (404, b"nothing here".as_slice()),
            "{target}"
        );
        assert_eq!(response.header("content-type"), Some("text/html; charset=utf-8"));
    }
    assert!(send(server.address, "HEAD", "/missing", &[]).body.is_empty());
}

#[test]
fn a_404_page_outside_the_root_is_not_used() {
    let parent = tempfile::tempdir().unwrap();
    let root = parent.path().join("site");
    fs::create_dir(&root).unwrap();
    fs::write(parent.path().join("secret"), "secret").unwrap();
    symlink("../secret", root.join("404.html")).unwrap();
    let server = ServerProcess::start(&root, LOOPBACK, &[]);
    let response = get(server.address, "/missing");
    assert_eq!((response.status, response.body.as_slice()), (404, b"404 Not Found\n".as_slice()));
}

#[test]
fn unknown_paths_open_the_single_page_application() {
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join("index.html"), "app").unwrap();
    fs::write(root.path().join("real.txt"), "real").unwrap();
    fs::write(root.path().join(".env"), "SECRET").unwrap();
    let arguments = ["--fallback", "index.html", "--cache-control", "max-age=60"];
    let server = ServerProcess::start(root.path(), LOOPBACK, &arguments);
    for target in ["/users/7", "/users/7/", "/real.txt/x"] {
        let response = get(server.address, target);
        assert_eq!((response.status, response.body.as_slice()), (200, b"app".as_slice()), "{target}");
        // The path may become a real file later, so the long lifetime must not apply to it.
        assert_eq!(response.header("cache-control"), Some("no-cache"));
    }
    assert_eq!(get(server.address, "/real.txt").body, b"real");
    assert_eq!(get(server.address, "/.env").status, 404);
    assert_eq!(get(server.address, "/../x").status, 400);
}

#[test]
fn unusable_fallbacks_stop_the_start() {
    let parent = tempfile::tempdir().unwrap();
    let root = parent.path().join("site");
    fs::create_dir_all(root.join("folder")).unwrap();
    fs::write(root.join(".env"), "").unwrap();
    fs::write(parent.path().join("secret"), "").unwrap();
    symlink("../secret", root.join("link")).unwrap();
    for fallback in ["missing.html", "folder", "../secret", "link", ".env"] {
        let output = run_to_end(&root, &["--fallback", fallback]);
        assert_eq!(output.status.code(), Some(1), "{fallback}");
        assert!(String::from_utf8_lossy(&output.stderr).contains("--fallback"), "{fallback}");
    }
}

#[test]
fn cache_control_applies_to_files_only() {
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join("a.txt"), "a").unwrap();
    fs::create_dir(root.path().join("docs")).unwrap();
    let server = ServerProcess::start(root.path(), LOOPBACK, &["--cache-control", "public, max-age=60"]);
    let etag = get(server.address, "/a.txt").header("etag").unwrap().to_owned();
    let file = "public, max-age=60";
    let cases = [
        ("/a.txt", ("Accept", "*/*"), 200, file),
        ("/a.txt", ("Range", "bytes=0-0"), 206, file),
        ("/a.txt", ("If-None-Match", etag.as_str()), 304, file),
        ("/docs", ("Accept", "*/*"), 301, "no-cache"),
        ("/missing", ("Accept", "*/*"), 404, "no-cache"),
    ];
    for (target, header, status, expected) in cases {
        let response = send(server.address, "GET", target, &[header]);
        assert_eq!((response.status, response.header("cache-control")), (status, Some(expected)), "{target}");
    }
    let invalid = run_to_end(root.path(), &["--cache-control", "a\r\nX-Injected: 1"]);
    assert_eq!(invalid.status.code(), Some(2));
}

#[test]
fn clean_urls_find_html_files_under_the_same_rules() {
    let parent = tempfile::tempdir().unwrap();
    let root = parent.path().join("site");
    fs::create_dir_all(root.join("both")).unwrap();
    for name in ["about.html", "about.txt", "both.html", "both/index.html", ".hidden.html", "404.html"] {
        fs::write(root.join(name), name).unwrap();
    }
    fs::write(parent.path().join("secret.html"), "secret").unwrap();
    symlink("../secret.html", root.join("leak.html")).unwrap();
    let server = ServerProcess::start(&root, LOOPBACK, &["--clean-urls"]);
    let cases = [
        ("/about", 200, "about.html"),
        ("/about.html", 200, "about.html"),
        ("/about.txt", 200, "about.txt"),
        ("/both/", 200, "both/index.html"),
        ("/both", 301, "301 Moved Permanently\n"),
        ("/about/", 404, "404.html"),
        ("/.hidden", 404, "404.html"),
        ("/leak", 404, "404.html"),
        ("/other", 404, "404.html"),
    ];
    for (target, status, body) in cases {
        let response = get(server.address, target);
        assert_eq!((response.status, response.text().as_str()), (status, body), "{target}");
    }
    assert_eq!(get(server.address, "/about").header("content-type"), Some("text/html; charset=utf-8"));
    let without = ServerProcess::start(&root, LOOPBACK, &[]);
    assert_eq!(get(without.address, "/about").status, 404);
}

#[test]
fn failed_preconditions_are_reported() {
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join("a.txt"), "hello").unwrap();
    let server = ServerProcess::start(root.path(), LOOPBACK, &[]);
    let etag = get(server.address, "/a.txt").header("etag").unwrap().to_owned();
    let cases = [
        (("If-Match", etag.as_str()), 206),
        (("If-Match", "\"old\""), 412),
        (("If-Unmodified-Since", "Sun, 09 Sep 2001 01:46:40 GMT"), 412),
    ];
    for (condition, status) in cases {
        let headers = [condition, ("Range", "bytes=0-1"), ("If-None-Match", "\"other\"")];
        assert_eq!(send(server.address, "GET", "/a.txt", &headers).status, status, "{condition:?}");
    }
}
