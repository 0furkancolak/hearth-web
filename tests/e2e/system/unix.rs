use std::{fs, os::unix::fs::PermissionsExt, path::Path, process::Command};

/// Every way of asking the server to stop.
pub const STOP_REQUESTS: [fn(u32); 2] = [interrupt, terminate];

pub fn prepare(_command: &mut Command) {}

pub fn interrupt(process: u32) {
    signal(process, libc::SIGINT);
}

pub fn terminate(process: u32) {
    signal(process, libc::SIGTERM);
}

pub fn ask_for_reload(process: u32) {
    signal(process, libc::SIGHUP);
}

fn signal(process: u32, signal: libc::c_int) {
    let process = libc::pid_t::try_from(process).unwrap();
    // SAFETY: `kill` takes no pointers and the child is not reaped yet, so the number is still ours.
    assert_eq!(unsafe { libc::kill(process, signal) }, 0);
}

pub fn assert_private(path: &Path) {
    let mode = fs::metadata(path).unwrap().permissions().mode();
    assert_eq!(mode & 0o077, 0, "{mode:o}");
}
