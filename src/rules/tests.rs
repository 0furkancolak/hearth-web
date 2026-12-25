use hyper::HeaderMap;
use serde::de::DeserializeOwned;

use super::{HeaderRule, Pattern, RedirectRule, RewriteRule};
use crate::request_path::RequestPath;

fn parse<T: DeserializeOwned>(text: &str) -> Result<T, toml::de::Error> {
    toml::from_str(text)
}

fn path(url: &str) -> RequestPath {
    RequestPath::parse(url).unwrap()
}

#[test]
fn patterns_match_whole_names() {
    let exact = Pattern::try_from("/a b".to_owned()).unwrap();
    assert!(exact.matches(&path("/a%20b")) && exact.matches(&path("//a%20b/")));
    assert!(!exact.matches(&path("/a%20b/c")) && !exact.matches(&path("/a")));
    let below = Pattern::try_from("/a/*".to_owned()).unwrap();
    assert!(below.matches(&path("/a")) && below.matches(&path("/a/b/c")));
    assert!(!below.matches(&path("/ab")));
    assert!(Pattern::try_from("/*".to_owned()).unwrap().matches(&path("/")));
}

#[test]
fn rejects_unusable_patterns() {
    for text in ["", "a", "/a/*/b", "/a*", "/../a", "/a/./b"] {
        assert!(Pattern::try_from(text.to_owned()).is_err(), "{text:?}");
    }
}

#[test]
fn redirects_carry_the_rest_and_the_query() {
    let rule: RedirectRule = parse("from = '/old/*'\nto = '/new/*'\nstatus = 308").unwrap();
    assert_eq!(rule.status(), 308);
    assert_eq!(rule.location(&path("/old/a%20b/"), Some("q=1")).as_deref(), Some("/new/a%20b/?q=1"));
    assert_eq!(rule.location(&path("/old"), None).as_deref(), Some("/new/"));
    assert_eq!(rule.location(&path("/other"), None), None);
    let fixed: RedirectRule = parse("from = '/x'\nto = 'https://example.test/?a=1'").unwrap();
    assert_eq!(fixed.location(&path("/x"), Some("b=2")).as_deref(), Some("https://example.test/?a=1"));
}

#[test]
fn visitors_cannot_choose_the_host_of_a_redirect() {
    let rule: RedirectRule = parse("from = '/*'\nto = '/*'").unwrap();
    for (url, expected) in [("//evil.test", "/evil.test"), ("/%5Cevil.test", "/%5Cevil.test")] {
        assert_eq!(rule.location(&path(url), None).as_deref(), Some(expected));
    }
    let absolute: RedirectRule = parse("from = '/*'\nto = 'https://example.test/*'").unwrap();
    assert_eq!(
        absolute.location(&path("/@evil.test"), None).as_deref(),
        Some("https://example.test/%40evil.test")
    );
}

#[test]
fn rejects_unusable_redirects() {
    let rejected = [
        "from = '/a'\nto = '//evil.test'",
        "from = '/a'\nto = 'javascript:alert(1)'",
        "from = '/a/*'\nto = 'https://example.test*'",
        "from = '/a'\nto = '/b/*'",
        "from = '/a'\nto = '/b'\nstatus = 200",
        "from = '/a'\nto = '/b'\ntypo = 1",
    ];
    for text in rejected {
        assert!(parse::<RedirectRule>(text).is_err(), "{text}");
    }
}

#[test]
fn rewrites_replace_the_matched_part() {
    let rule: RewriteRule = parse("from = '/v1/*'\nto = '/files/*'").unwrap();
    assert_eq!(rule.apply(&path("/v1/a/b/")).unwrap().directory_url(), "/files/a/b/");
    let fixed: RewriteRule = parse("from = '/app/*'\nto = '/app.html'").unwrap();
    let rewritten = fixed.apply(&path("/app/users/")).unwrap();
    assert_eq!((rewritten.display().as_str(), rewritten.has_trailing_slash()), ("/app.html", false));
    assert!(fixed.apply(&path("/other")).is_none());
}

#[test]
fn hsts_is_sent_over_https_only() {
    let rule: HeaderRule = parse("name = 'Strict-Transport-Security'\nvalue = 'max-age=60'").unwrap();
    let mut headers = HeaderMap::new();
    rule.apply(&path("/"), false, &mut headers);
    assert!(headers.is_empty());
    rule.apply(&path("/"), true, &mut headers);
    assert_eq!(headers["strict-transport-security"], "max-age=60");
}

#[test]
fn rejects_headers_that_would_corrupt_responses() {
    for (name, value) in [("Content-Length", "1"), ("Transfer-Encoding", "x"), ("a b", "x"), ("X-A", "a\\nb")]
    {
        let text = format!("name = \"{name}\"\nvalue = \"{value}\"");
        assert!(parse::<HeaderRule>(&text).is_err(), "{text}");
    }
}
