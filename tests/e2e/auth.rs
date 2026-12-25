use std::{
    fs::{self, File},
    io::{Read, Write},
    net::SocketAddr,
    os::unix::fs::symlink,
    process::{Command, Stdio},
    time::UNIX_EPOCH,
};

use hearth_web::auth::hash_password;
use tempfile::TempDir;

use crate::{
    client::{Response, get, send},
    process::{ServerProcess, run_to_end},
    proxy::Upstream,
    settings::{start, workspace},
};

/// `ayse:hunter2` and `bob:other` in Base64.
const AYSE: (&str, &str) = ("Authorization", "Basic YXlzZTpodW50ZXIy");
const BOB: (&str, &str) = ("Authorization", "Basic Ym9iOm90aGVy");

fn protected_workspace(rules: &str) -> TempDir {
    let directory = workspace(&format!("[[site]]\nroot = 'one'\n{rules}"));
    fs::write(directory.path().join("ayse"), hash_password("ayse", "hunter2").unwrap()).unwrap();
    fs::write(directory.path().join("bob"), hash_password("bob", "other").unwrap()).unwrap();
    let admin = directory.path().join("one/admin");
    fs::create_dir(&admin).unwrap();
    fs::write(admin.join("plan.html"), "plan").unwrap();
    directory
}

fn status(address: SocketAddr, target: &str, headers: &[(&str, &str)]) -> u16 {
    send(address, "GET", target, headers).status
}

fn assert_refused(response: &Response, target: &str) {
    assert_eq!(response.status, 401, "{target}");
    assert!(response.header("www-authenticate").unwrap().starts_with("Basic "), "{target}");
    assert!(!response.text().contains("plan"), "{target}");
}

#[test]
fn a_protected_directory_needs_the_password() {
    let directory = protected_workspace("auth = [{ path = '/admin', users = 'ayse' }]");
    let mut server = start(directory.path());
    let address = server.address;
    assert_eq!(status(address, "/", &[]), 200);
    for target in
        ["/admin", "/admin/", "/admin/plan.html", "/ADMIN/plan.html", "/%61dmin//plan.html", "/admin/missing"]
    {
        assert_refused(&get(address, target), target);
        assert_refused(&send(address, "GET", target, &[BOB]), target);
        assert_refused(&send(address, "POST", target, &[]), target);
    }
    assert_eq!(send(address, "GET", "/admin/plan.html", &[AYSE]).text(), "plan");
    assert_eq!(status(address, "/admin/../index.html", &[]), 400);

    server.signal(libc::SIGTERM);
    server.wait();
    let errors = server.stderr();
    assert!(errors.contains("warning: without TLS, passwords can be read"), "{errors}");
    assert!(!errors.contains("hunter2") && !errors.contains(AYSE.1), "{errors}");
}

#[test]
fn no_other_way_leads_to_protected_files() {
    let directory = protected_workspace(
        "list = true
        clean_urls = true
        precompressed = true
        auth = [{ path = '/admin', users = 'ayse' }, { path = '/note', users = 'ayse' }]
        rewrite = [{ from = '/shown/*', to = '/admin/*' }]",
    );
    let root = directory.path().join("one");
    symlink("admin", root.join("link")).unwrap();
    symlink("admin/plan.html", root.join("page.html")).unwrap();
    symlink("admin/plan.html", root.join("404.html")).unwrap();
    fs::write(root.join("open.txt"), "open").unwrap();
    // A stored copy only counts if it is not older, and the plan was written first.
    File::options().write(true).open(root.join("open.txt")).unwrap().set_modified(UNIX_EPOCH).unwrap();
    symlink("admin/plan.html", root.join("open.txt.gz")).unwrap();
    fs::write(root.join("note.html"), "the plan").unwrap();
    let server = start(directory.path());
    let targets = [
        "/link/plan.html",
        "/link/plan",
        "/link/",
        "/page.html",
        "/page",
        "/missing",
        "/shown/plan.html",
        "/note.html",
    ];
    for target in targets {
        assert_refused(&get(server.address, target), target);
        assert_ne!(status(server.address, target, &[AYSE]), 401, "{target}");
    }
    let compressed = [("Accept-Encoding", "gzip")];
    assert_refused(&send(server.address, "GET", "/open.txt", &compressed), "/open.txt");
}

#[test]
fn the_most_specific_rule_decides() {
    let directory =
        protected_workspace("auth = [{ path = '/', users = 'ayse' }, { path = '/admin', users = 'bob' }]");
    let server = start(directory.path());
    let cases =
        [("/", AYSE, 200), ("/", BOB, 401), ("/admin/plan.html", BOB, 200), ("/admin/plan.html", AYSE, 401)];
    for (target, credentials, expected) in cases {
        assert_eq!(status(server.address, target, &[credentials]), expected, "{target} {credentials:?}");
    }
}

#[test]
fn passwords_are_not_passed_on_to_services() {
    let upstream = Upstream::answering("HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n");
    let to = upstream.address;
    let directory = protected_workspace(&format!(
        "auth = [{{ path = '/api', users = 'ayse' }}]
        proxy = [{{ path = '/api', to = 'http://{to}' }}, {{ path = '/own', to = 'http://{to}' }}]"
    ));
    let server = start(directory.path());
    assert_eq!(status(server.address, "/api/x", &[]), 401);
    assert_eq!(status(server.address, "/api/x", &[AYSE]), 200);
    assert!(!upstream.request().contains("authorization"));
    assert_eq!(status(server.address, "/own/x", &[AYSE]), 200);
    assert!(upstream.request().contains("authorization"), "the service checks this path itself");
}

#[test]
fn password_files_inside_a_site_or_with_plain_passwords_stop_the_start() {
    let directory = protected_workspace("auth = [{ path = '/admin', users = 'one/users' }]");
    let settings = directory.path().join("hearth.toml");
    let settings = settings.to_str().unwrap();
    let start = || {
        let output = run_to_end("--config".as_ref(), &[settings]);
        assert_eq!(output.status.code(), Some(1));
        String::from_utf8(output.stderr).unwrap()
    };
    fs::write(directory.path().join("one/users"), hash_password("bob", "other").unwrap()).unwrap();
    assert!(start().contains("inside the served directory"));
    fs::write(directory.path().join("one/users"), "bob:hunter2").unwrap();
    let error = start();
    assert!(error.contains("hash-password") && !error.contains("hunter2"), "{error}");
}

#[test]
fn hash_password_refuses_a_bad_name_before_asking_for_the_password() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_hearth-web"))
        .args(["hash-password", "a:b"])
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // Nothing is ever written there, so a program that asks first would not end.
    let _password_input = child.stdin.take();
    let mut error = String::new();
    child.stderr.take().unwrap().read_to_string(&mut error).unwrap();
    assert!(error.contains("cannot be used"), "{error}");
    assert_eq!(child.wait().unwrap().code(), Some(1));
}

#[test]
fn hash_password_prints_a_usable_line() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_hearth-web"))
        .args(["hash-password", "ayse"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"hunter2\n").unwrap();
    let line = String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap();
    assert!(!line.contains("hunter2"));

    let directory = protected_workspace("auth = [{ path = '/admin', users = 'ayse' }]");
    fs::write(directory.path().join("ayse"), line).unwrap();
    let server: ServerProcess = start(directory.path());
    assert_eq!(status(server.address, "/admin/plan.html", &[AYSE]), 200);
}
