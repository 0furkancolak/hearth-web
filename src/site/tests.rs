use std::{
    fs, io::ErrorKind, os::unix::fs::symlink, path::Path, process::Command, sync::mpsc, thread,
    time::Duration,
};

use super::{Found, Site, content_type};
use crate::{config::SiteOptions, request_path::RequestPath};

fn is_served(site: &Site, url_path: &str) -> bool {
    matches!(site.find(&RequestPath::parse(url_path).unwrap()), Ok(Found::File(_)))
}

#[test]
fn guesses_content_types() {
    let expected = [
        ("a.html", "text/html; charset=utf-8"),
        ("a.css", "text/css; charset=utf-8"),
        ("a.js", "text/javascript; charset=utf-8"),
        ("a.json", "application/json"),
        ("a.svg", "image/svg+xml"),
        ("a.wasm", "application/wasm"),
        ("a.PNG", "image/png"),
        ("unknown", "application/octet-stream"),
    ];
    for (name, content_type_header) in expected {
        assert_eq!(content_type(Path::new(name)), content_type_header, "{name}");
    }
}

#[test]
fn follows_only_symlinks_that_stay_inside() {
    let parent = tempfile::tempdir().unwrap();
    let root = parent.path().join("site");
    fs::create_dir_all(root.join("docs")).unwrap();
    fs::write(root.join("docs/page.txt"), "page").unwrap();
    fs::write(parent.path().join("secret.txt"), "secret").unwrap();
    symlink("docs/page.txt", root.join("inside")).unwrap();
    symlink("../secret.txt", root.join("relative")).unwrap();
    symlink(parent.path().join("secret.txt"), root.join("absolute")).unwrap();
    symlink("..", root.join("up")).unwrap();
    symlink("loop", root.join("loop")).unwrap();

    let site = Site::open(&root, SiteOptions::default()).unwrap();
    assert!(is_served(&site, "/inside"));
    for escaping in ["/relative", "/absolute", "/up/secret.txt", "/loop"] {
        assert!(!is_served(&site, escaping), "{escaping}");
    }
}

#[test]
fn refuses_secrets_inside_the_root() {
    let parent = tempfile::tempdir().unwrap();
    let root = parent.path().join("site");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("key.pem"), "").unwrap();
    fs::write(parent.path().join("key.pem"), "").unwrap();

    let site = Site::open(&root, SiteOptions::default()).unwrap();
    assert!(site.ensure_outside(&root.join("key.pem")).is_err());
    assert!(site.ensure_outside(&root.join("../key.pem")).is_ok());
}

#[test]
#[cfg(target_os = "macos")]
fn refuses_secrets_inside_the_root_under_their_other_name() {
    let root = tempfile::tempdir().unwrap();
    let same_root = Path::new("/System/Volumes/Data")
        .join(root.path().canonicalize().unwrap().strip_prefix("/").unwrap());
    let site = Site::open(root.path(), SiteOptions::default()).unwrap();
    assert!(same_root.exists());
    assert!(site.ensure_outside(&same_root.join("new/key.pem")).is_err());
}

#[test]
fn opening_a_fifo_fails_instead_of_waiting_for_a_writer() {
    let root = tempfile::tempdir().unwrap();
    assert!(Command::new("mkfifo").arg(root.path().join("fifo")).status().unwrap().success());
    let site = Site::open(root.path(), SiteOptions::default()).unwrap();
    let (send, outcome) = mpsc::channel();
    // Skips the first check, as if the file had been swapped right after it.
    thread::spawn(move || send.send(site.open_without_blocking(Path::new("fifo")).map(drop)));
    let error = outcome.recv_timeout(Duration::from_secs(5)).expect("open blocked").unwrap_err();
    assert_eq!(error.kind(), ErrorKind::NotFound);
}
