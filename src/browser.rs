//! Opens the site in the default browser.

use std::{
    net::{Ipv4Addr, SocketAddr},
    process::Stdio,
    thread,
};

use crate::{log, platform::browser_command};

pub fn open_browser(scheme: &str, address: SocketAddr) {
    let host = match address.ip() {
        // Listening on every address includes this one, which browsers can open.
        ip if ip.is_unspecified() => Ipv4Addr::LOCALHOST.into(),
        ip => ip,
    };
    let url = format!("{scheme}://{}/", SocketAddr::new(host, address.port()));
    let mut command = browser_command(&url);
    match command.stdin(Stdio::null()).stdout(Stdio::null()).spawn() {
        // The program may keep running, but it has to be waited for in the end.
        Ok(mut child) => drop(thread::spawn(move || child.wait())),
        Err(error) => {
            let opener = command.get_program().display();
            log::warning(format_args!("cannot open the browser with {opener}: {error}"));
        }
    }
}
