//! Follows SIGHUP: the usual request to read the settings again, but also what a program
//! receives when its terminal window is closed.

use std::{
    fs::File,
    io::{self, Write},
    path::PathBuf,
};

use tokio::signal::unix::{Signal, SignalKind, signal};
use tokio_util::sync::CancellationToken;

use crate::{log, reload::Reloader, settings::Settings};

const TERMINAL: &str = "/dev/tty";

pub struct Hangups {
    signal: Signal,
    /// Whether losing the terminal means that the user is gone.
    depends_on_terminal: bool,
}

impl Hangups {
    pub fn listen() -> io::Result<Self> {
        // Checked before the handler below replaces what `nohup` set up.
        let depends_on_terminal = has_terminal() && !is_ignored();
        Ok(Self { signal: signal(SignalKind::hangup())?, depends_on_terminal })
    }

    /// Reads the settings again on every signal until the terminal is gone.
    pub async fn follow(
        mut self,
        reloader: Reloader,
        settings: Option<PathBuf>,
        shutdown: CancellationToken,
    ) {
        while self.signal.recv().await.is_some() {
            if self.depends_on_terminal && !has_terminal() {
                return shutdown.cancel();
            }
            reloader.reopen_log();
            if let Some(path) = &settings {
                match Settings::read(path).and_then(|config| reloader.apply(config)) {
                    Ok(()) => log::info(format_args!("read {} again", path.display())),
                    Err(error) => log::error(format_args!("keeping the current settings: {error:#}")),
                }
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
