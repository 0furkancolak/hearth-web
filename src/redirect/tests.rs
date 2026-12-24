use hyper::{Request, Response, header::LOCATION};

use super::{HttpsRedirect, OwnHosts};
use crate::body::Body;

fn redirect(https_port: u16, uri: &str, host: &str) -> Response<Body> {
    let hosts = OwnHosts::Domains(vec!["example.test".to_owned(), "::1".to_owned()]);
    let request = Request::builder().uri(uri).header("host", host).body(()).unwrap();
    HttpsRedirect { hosts, https_port }.respond(&request)
}

fn location(response: &Response<Body>) -> Option<&str> {
    response.headers().get(LOCATION).map(|value| value.to_str().unwrap())
}

#[test]
fn the_default_port_is_left_out() {
    assert_eq!(location(&redirect(443, "/a?b", "example.test:80")), Some("https://example.test/a?b"));
    assert_eq!(location(&redirect(8443, "/", "example.test")), Some("https://example.test:8443/"));
    assert_eq!(location(&redirect(8443, "/", "[::1]:8080")), Some("https://[::1]:8443/"));
}

#[test]
fn foreign_hosts_are_not_redirected() {
    for host in ["evil.test", "example.test.evil.test", "example.test@evil.test"] {
        assert_eq!(location(&redirect(443, "/", host)), None, "{host}");
    }
    assert_eq!(location(&redirect(443, "http://evil.test/", "example.test")), None);
}
