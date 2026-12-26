use std::{
    fs,
    io::BufRead,
    path::Path,
    process::{Command, Output},
};
#[cfg(unix)]
use std::{
    thread,
    time::{Duration, Instant},
};

#[cfg(unix)]
use crate::client::PATIENCE;
use crate::{client::get, process::ServerProcess, settings::workspace};

fn run(arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_hearth-web")).args(arguments).output().unwrap()
}

fn check(directory: &Path) -> Output {
    run(&["check", directory.join("hearth.toml").to_str().unwrap()])
}

#[test]
fn check_finds_mistakes_without_changing_anything() {
    let log = "log = { file = 'access.log' }\n";
    let acme = "acme = { domains = ['a.test'], cache = 'cache', directory = 'https://127.0.0.1:1/dir' }\n";
    let good = workspace(&format!("{log}{acme}[[site]]\nroot = 'one'\n"));
    let output = check(good.path());
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert!(String::from_utf8_lossy(&output.stdout).contains("is fine"));
    for created in ["access.log", "cache"] {
        assert!(!good.path().join(created).exists(), "{created}");
    }

    let cases = [
        ("[[site]]\nroot = 'missing'\n", "cannot serve"),
        ("[[site]]\nroot = 'one'\nrewrite = [{ from = 'x', to = '/y' }]\n", "must start with"),
        ("[[certificate]]\ncert = 'c.pem'\nkey = 'k.pem'\n[[site]]\nroot = 'one'\n", "c.pem"),
        ("[[site]]\nroot = 'one'\nauth = [{ path = '/', users = 'nobody' }]\n", "password file"),
    ];
    for (settings, message) in cases {
        let output = check(workspace(settings).path());
        assert_eq!(output.status.code(), Some(1), "{settings}");
        assert!(String::from_utf8_lossy(&output.stderr).contains(message), "{settings}");
    }
}

#[test]
fn check_warns_about_settings_that_visitors_can_read() {
    let output = check(workspace("[[site]]\nroot = '.'\n").path());
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("visitors may read it"));
}

#[test]
fn completions_cover_the_options() {
    for shell in ["bash", "zsh", "fish"] {
        let output = run(&["completions", shell]);
        assert!(output.status.success());
        let script = String::from_utf8(output.stdout).unwrap();
        assert!(script.contains("precompressed") && script.contains("hash-password"), "{shell}");
    }
}

#[test]
fn lan_is_reachable_and_announced_only_on_request() {
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join("index.html"), "home").unwrap();
    let mut server = ServerProcess::start(root.path(), "127.0.0.1:0", &["--lan"]);
    assert!(server.address.ip().is_unspecified());
    let local = ([127, 0, 0, 1], server.address.port()).into();
    assert_eq!(get(local, "/").text(), "home");
    // A computer without a network gets a warning instead, so only the first line is certain.
    let private = ServerProcess::start(root.path(), "127.0.0.1:0", &[]);
    assert!(private.address.ip().is_loopback());
    server.stop();
    assert!(server.wait().success());
    let lines: Vec<_> = server.stdout.take().unwrap().lines().map(Result::unwrap).collect();
    let announces = lines.iter().any(|line| line.contains("everyone on this network can open http://"));
    assert!(announces || server.stderr().contains("does not seem to be on a network"), "{lines:?}");
}

/// On Windows the opener is not looked up in `PATH`, so a unit test checks its arguments instead.
#[test]
#[cfg(unix)]
fn open_hands_a_reachable_url_to_the_system() {
    use std::os::unix::fs::PermissionsExt;

    let directory = tempfile::tempdir().unwrap();
    let opened = directory.path().join("opened");
    for name in ["open", "xdg-open"] {
        let program = directory.path().join(name);
        let script = format!("#!/bin/sh\necho \"$1\" > {0}.new && mv {0}.new {0}\n", opened.display());
        fs::write(&program, script).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let path = format!("{}:/usr/bin:/bin", directory.path().display());
    let mut command = Command::new(env!("CARGO_BIN_EXE_hearth-web"));
    command.args(["--open", "--lan", "--listen", "127.0.0.1:0"]).arg(directory.path()).env("PATH", path);
    let server = ServerProcess::spawn(&mut command);
    let deadline = Instant::now() + PATIENCE;
    while !opened.exists() {
        assert!(Instant::now() < deadline, "nothing was opened");
        thread::sleep(Duration::from_millis(20));
    }
    let expected = format!("http://127.0.0.1:{}/\n", server.address.port());
    assert_eq!(fs::read_to_string(&opened).unwrap(), expected);
}
