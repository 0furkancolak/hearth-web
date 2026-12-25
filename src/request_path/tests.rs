use std::path::Path;

use super::{InvalidPath, RequestPath};

#[test]
fn decodes_segments() {
    let path = RequestPath::parse("/a%20b/%C3%A7.txt").unwrap();
    assert_eq!(path.relative(), Path::new("a b/ç.txt"));
    assert!(!path.has_trailing_slash());
}

#[test]
fn root_is_the_current_directory() {
    let path = RequestPath::parse("/").unwrap();
    assert_eq!(path.relative(), Path::new("."));
    assert!(path.has_trailing_slash());
}

#[test]
fn rejects_navigation_and_unsafe_names() {
    let rejected = [
        "/..",
        "/../x",
        "/a/../b",
        "/%2e%2e/x",
        "/.%2E/x",
        "/a%2fb",
        "/..%2fx",
        "/a%00",
        "/%ff",
        "/./x",
        "*",
        "",
    ];
    for raw in rejected {
        assert_eq!(RequestPath::parse(raw).unwrap_err(), InvalidPath, "{raw:?}");
    }
}

#[test]
fn directory_url_stays_on_this_host() {
    assert_eq!(RequestPath::parse("//evil.test").unwrap().directory_url(), "/evil.test/");
    assert_eq!(RequestPath::parse("/%5Cevil.test").unwrap().directory_url(), "/%5Cevil.test/");
    assert_eq!(RequestPath::parse("/a%20b/c").unwrap().directory_url(), "/a%20b/c/");
}

#[test]
fn recognises_hidden_names_in_any_position() {
    for raw in [
        "/.env",
        "/.git/config",
        "/a/.git/config",
        "/%2eenv",
        "/%2Egit",
        "/.well-known/.env",
        "/a/.well-known",
        "/.ENV",
        "/.GIT/config",
        "/.WELL-KNOWN/x",
        "/%E2%80%8C.env",
        "/a/%EF%BB%BF%E2%80%8E.git/config",
    ] {
        assert!(RequestPath::parse(raw).unwrap().is_hidden(), "{raw}");
    }
    for raw in ["/", "/a.b/c.txt", "/.well-known/security.txt", "/%E2%80%8Ca.b"] {
        assert!(!RequestPath::parse(raw).unwrap().is_hidden(), "{raw}");
    }
}
