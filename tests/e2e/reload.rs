use std::{
    fs,
    io::{BufRead, Read},
    path::Path,
};

use crate::{
    client::get,
    process::ServerProcess,
    settings::{get_from, start, workspace},
};

fn change_settings(directory: &Path, sites: &str) {
    fs::write(directory.join("hearth.toml"), format!("listen = '127.0.0.1:0'\n{sites}")).unwrap();
}

/// Asks for new settings and waits until they are in use.
fn reload(server: &mut ServerProcess) {
    server.signal(libc::SIGHUP);
    let mut line = String::new();
    while !line.contains("again") {
        line.clear();
        assert_ne!(server.stdout.as_mut().unwrap().read_line(&mut line).unwrap(), 0);
    }
}

#[test]
fn sites_change_without_a_restart() {
    let directory = workspace("[[site]]\nroot = 'one'\n");
    let mut server = start(directory.path());
    assert_eq!(get(server.address, "/").text(), "one");
    change_settings(
        directory.path(),
        "[[site]]\nroot = 'one'\n[[site]]\nhosts = ['two.test']\nroot = 'two'\n",
    );
    reload(&mut server);
    assert_eq!(get_from(server.address, "two.test", "/").text(), "two");
    assert_eq!(get(server.address, "/").text(), "one");
}

#[test]
fn broken_settings_are_reported_and_ignored() {
    let directory = workspace("[[site]]\nroot = 'one'\n");
    let server = start(directory.path());
    change_settings(directory.path(), "[[site]]\nroot = 'missing'\n");
    server.signal(libc::SIGHUP);
    server.wait_for_error("keeping the current settings");
    assert_eq!(get(server.address, "/").text(), "one");
}

#[test]
fn a_new_root_must_not_contain_files_that_are_in_use() {
    let directory = workspace("log = { file = 'logs/access.log' }\n[[site]]\nroot = 'one'\n");
    fs::create_dir(directory.path().join("logs")).unwrap();
    let server = start(directory.path());
    // The new settings alone would be fine, but the running server still writes there.
    change_settings(directory.path(), "[[site]]\nroot = 'logs'\nlist = true\n");
    server.signal(libc::SIGHUP);
    server.wait_for_error("is inside the served directory");
    assert_eq!(get(server.address, "/").text(), "one");
}

#[test]
fn changes_that_need_a_restart_are_mentioned() {
    let directory = workspace("[[site]]\nroot = 'one'\n");
    let mut server = start(directory.path());
    change_settings(directory.path(), "max_connections = 5\n[[site]]\nroot = 'two'\n");
    reload(&mut server);
    server.wait_for_error("take effect after a restart");
    assert_eq!(get(server.address, "/").text(), "two");
}

#[test]
fn without_a_file_to_read_again_the_signal_ends_the_server() {
    let root = tempfile::tempdir().unwrap();
    let mut server = ServerProcess::start(root.path(), "127.0.0.1:0", &[]);
    server.signal(libc::SIGHUP);
    assert!(!server.wait().success());
    let mut rest = String::new();
    server.stdout.take().unwrap().read_to_string(&mut rest).unwrap();
}
