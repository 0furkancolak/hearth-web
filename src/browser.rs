//! Opens the site in the default browser. How to do that depends on the platform.

use std::{
    net::{Ipv4Addr, SocketAddr},
    process::{Command, Stdio},
    thread,
};

use crate::log;

#[cfg(target_os = "macos")]
const OPENER: &str = "open";
#[cfg(not(target_os = "macos"))]
const OPENER: &str = "xdg-open";

pub fn open_browser(scheme: &str, address: SocketAddr) {
    let host = match address.ip() {
        // Listening on every address includes this one, which browsers can open.
        ip if ip.is_unspecified() => Ipv4Addr::LOCALHOST.into(),
        ip => ip,
    };
    let url = format!("{scheme}://{}/", SocketAddr::new(host, address.port()));
    let started = Command::new(OPENER).arg(url).stdin(Stdio::null()).stdout(Stdio::null()).spawn();
    match started {
        // The program may keep running, but it has to be waited for in the end.
        Ok(mut child) => drop(thread::spawn(move || child.wait())),
        Err(error) => log::warning(format_args!("cannot open the browser with {OPENER}: {error}")),
    }
}
