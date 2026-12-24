use std::{fs, os::unix::fs::symlink, path::Path};

use super::{Found, Site, content_type};
use crate::request_path::RequestPath;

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

    let site = Site::open(&root).unwrap();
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

    let site = Site::open(&root).unwrap();
    assert!(site.ensure_outside(&root.join("key.pem")).is_err());
    assert!(site.ensure_outside(&root.join("../key.pem")).is_ok());
}
