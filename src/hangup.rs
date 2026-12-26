//! Follows SIGHUP: the usual request to read the settings again, but also what a program
//! receives when its terminal window is closed.

use std::{
    fs::File,
    io::{self, Write},
    path::PathBuf,
};

use tokio::signal::unix::{Signal, SignalKind, signal};
use tokio_util::sync::CancellationToken;

use crate::reload::Reloader;

const TERMINAL: &str = "/dev/tty";

pub struct Hangups {
    signal: Signal,
    /// Whether losing the terminal means that the user is gone.
    depends_on_terminal: bool,
    settings: Option<PathBuf>,
}

impl Hangups {
    pub fn listen(settings: Option<PathBuf>) -> io::Result<Self> {
        // Checked before the handler below replaces what `nohup` set up.
        let depends_on_terminal = has_terminal() && !is_ignored();
        Ok(Self { signal: signal(SignalKind::hangup())?, depends_on_terminal, settings })
    }

    /// Reads the settings again on every signal until the terminal is gone.
    pub async fn follow(mut self, reloader: Reloader, shutdown: CancellationToken) {
        while self.signal.recv().await.is_some() {
            if self.depends_on_terminal && !has_terminal() {
                return shutdown.cancel();
            }
            reloader.reopen_log();
            if let Some(path) = &self.settings {
                reloader.read_again(path);
            }
        }
    }
}

/// Opening this file fails without a controlling terminal. macOS still opens it for the first
/// process of a closed window, and only writing, even of nothing, tells that the window is gone.
fn has_terminal() -> bool {
    File::options().write(true).open(TERMINAL).and_then(|mut terminal| terminal.write(&[])).is_ok()
}

fn is_ignored() -> bool {
    // SAFETY: a zeroed `sigaction` is valid, and a null new action only reads the current one.
    unsafe {
        let mut current: libc::sigaction = std::mem::zeroed();
        libc::sigaction(libc::SIGHUP, std::ptr::null(), &mut current) == 0
            && current.sa_sigaction == libc::SIG_IGN
    }
}
