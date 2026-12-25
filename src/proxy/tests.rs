use hyper::{HeaderMap, header::COOKIE};

use super::{ProxyRule, join_cookies, remove_hop_by_hop};
use crate::request_path::RequestPath;

fn rule(text: &str) -> Result<ProxyRule, toml::de::Error> {
    toml::from_str(text)
}

fn target(rule: &ProxyRule, url: &str, query: Option<&str>) -> String {
    let path = RequestPath::parse(url).unwrap();
    rule.target(&path, query).ok().unwrap().to_string()
}

#[test]
fn builds_the_target_from_checked_names() {
    let keeping = rule("path = '/api'\nto = 'http://127.0.0.1:3000'").unwrap();
    assert_eq!(target(&keeping, "/api/a%20b/@x:1/", Some("q=1")), "/api/a%20b/@x:1/?q=1");
    assert_eq!(target(&keeping, "//api//users", None), "/api/users");
    let stripping = rule("path = '/api/*'\nto = 'http://127.0.0.1:3000'\nstrip_prefix = true").unwrap();
    assert_eq!(target(&stripping, "/api/users", None), "/users");
    assert_eq!(target(&stripping, "/api/", None), "/");
    assert_eq!(target(&stripping, "/api/a%3Fb%23c", None), "/a%3Fb%23c");
    assert!(!stripping.matches(&RequestPath::parse("/apis").unwrap()));
}

#[test]
fn rejects_unusable_targets() {
    for to in ["https://a.test", "http://a.test/base", "http://u:p@a.test", "127.0.0.1:3000", "/x", "ftp://a"]
    {
        assert!(rule(&format!("path = '/api'\nto = '{to}'")).is_err(), "{to}");
    }
}

#[test]
fn connection_headers_are_removed_with_everything_they_list() {
    let mut headers = HeaderMap::new();
    let fields = [
        ("connection", "X-Secret, close"),
        ("x-secret", "1"),
        ("keep-alive", "1"),
        ("te", "x"),
        ("x-kept", "1"),
    ];
    for (name, value) in fields {
        headers.insert(name, value.parse().unwrap());
    }
    remove_hop_by_hop(&mut headers);
    assert_eq!(headers.keys().map(|name| name.as_str()).collect::<Vec<_>>(), ["x-kept"]);
}

#[test]
fn split_cookies_are_joined() {
    let mut headers = HeaderMap::new();
    headers.append(COOKIE, "a=1".parse().unwrap());
    headers.append(COOKIE, "b=2".parse().unwrap());
    join_cookies(&mut headers);
    assert_eq!(headers.get_all(COOKIE).iter().collect::<Vec<_>>(), ["a=1; b=2"]);
}
