use std::{fs, net::SocketAddr, path::Path};

use tempfile::TempDir;

use crate::{
    client::{Response, connect, exchange, send},
    process::{ServerProcess, run_to_end},
    tls::{Fixture, get_over_tls},
};

/// A directory with two sites and a settings file next to them.
pub fn workspace(settings: &str) -> TempDir {
    let directory = tempfile::tempdir().unwrap();
    for site in ["one", "two"] {
        fs::create_dir(directory.path().join(site)).unwrap();
        fs::write(directory.path().join(site).join("index.html"), site).unwrap();
    }
    fs::write(directory.path().join("hearth.toml"), format!("listen = '127.0.0.1:0'\n{settings}")).unwrap();
    directory
}

pub fn start(directory: &Path) -> ServerProcess {
    ServerProcess::start_with(&["--config", directory.join("hearth.toml").to_str().unwrap()])
}

pub fn get_from(address: SocketAddr, host: &str, target: &str) -> Response {
    let text = format!("GET {target} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
    exchange(&mut connect(address), &text)
}

#[test]
fn sites_are_chosen_by_host_name() {
    let directory = workspace("[[site]]\nhosts = ['one.test']\nroot = 'one'\n[[site]]\nroot = 'two'\n");
    let server = start(directory.path());
    for (host, body) in [("one.test", "one"), ("ONE.test.:80", "one"), ("other.test", "two"), ("", "two")] {
        assert_eq!(get_from(server.address, host, "/").text(), body, "{host:?}");
    }

    let named_only = workspace("[[site]]\nhosts = ['one.test']\nroot = 'one'\n");
    let server = start(named_only.path());
    assert_eq!(get_from(server.address, "other.test", "/").status, 421);
}

#[test]
fn each_host_gets_its_own_certificate() {
    let (one, two) = (Fixture::for_host("one.test"), Fixture::for_host("two.test"));
    let pair = |fixture: &Fixture| {
        format!(
            "[[certificate]]\ncert = {:?}\nkey = {:?}\n",
            fixture.path("cert.pem"),
            fixture.path("key.pem")
        )
    };
    let directory = workspace(&format!("{}{}[[site]]\nroot = 'one'\n", pair(&one), pair(&two)));
    let server = start(directory.path());
    for (host, fixture) in [("one.test", &one), ("two.test", &two)] {
        assert_eq!(get_over_tls(server.address, host, "/", &fixture.certificate).text(), "one");
    }
}

#[test]
fn rules_redirect_rewrite_and_add_headers() {
    let directory = workspace(
        "[[site]]
        root = 'one'
        redirect = [{ from = '/old/*', to = '/new/*', status = 302 }]
        rewrite = [{ from = '/app/*', to = '/index.html' }, { from = '/leak', to = '/.env' }]
        [[site.header]]
        name = 'Content-Security-Policy'
        value = \"default-src 'self'\"
        [[site.header]]
        path = '/app/*'
        name = 'Cache-Control'
        value = 'no-store'
        [[site.header]]
        name = 'Strict-Transport-Security'
        value = 'max-age=60'
        ",
    );
    fs::write(directory.path().join("one/.env"), "SECRET").unwrap();
    let server = start(directory.path());

    let moved = send(server.address, "GET", "/old/a%20b?q=1", &[]);
    assert_eq!((moved.status, moved.header("location")), (302, Some("/new/a%20b?q=1")));
    let rewritten = send(server.address, "GET", "/app/users/7", &[]);
    assert_eq!((rewritten.status, rewritten.text().as_str()), (200, "one"));
    assert_eq!(rewritten.header("cache-control"), Some("no-store"));
    let missing = send(server.address, "GET", "/missing", &[]);
    assert_eq!(missing.header("content-security-policy"), Some("default-src 'self'"));
    assert_eq!(missing.header("strict-transport-security"), None);
    assert_eq!(send(server.address, "GET", "/leak", &[]).status, 404);
    assert_eq!(send(server.address, "GET", "/app/../x", &[]).status, 400);
}

#[test]
fn unusable_settings_files_stop_the_start() {
    let cases = [
        ("[[site]]\nroot = 'missing'\n", "cannot serve"),
        ("[[site]]\nroot = 'one'\ntypo = 1\n", "typo"),
        ("[[site]]\nroot = 'one'\n[[site]]\nroot = 'two'\n", "only one site"),
        ("[[site]]\nroot = 'one'\nhosts = ['a.test', 'A.test']\n", "claim the host"),
        (
            "[[certificate]]\ncert = 'two/c.pem'\nkey = 'k'\n[[site]]\nroot = 'one'\n[[site]]\nhosts = ['a.test']\nroot = 'two'\n",
            "inside the served directory",
        ),
    ];
    for (settings, message) in cases {
        let directory = workspace(settings);
        let output =
            run_to_end(Path::new("--config"), &[directory.path().join("hearth.toml").to_str().unwrap()]);
        assert_eq!(output.status.code(), Some(1), "{settings}");
        let errors = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(errors.contains(message), "{settings}\n{errors}");
    }
}
