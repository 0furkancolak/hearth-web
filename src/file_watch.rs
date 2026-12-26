//! Windows has no signal that asks a program to read its settings again, so saving the file is
//! the request.

use std::{
    fs, io,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use tokio_util::sync::CancellationToken;

use crate::reload::Reloader;

const CHECK_INTERVAL: Duration = Duration::from_secs(2);

pub struct FileWatch {
    settings: Option<PathBuf>,
    /// The settings in use.
    known: Option<Saved>,
}

/// The clock of Windows advances in steps of up to 16 ms, so two saves can carry the same time
/// and only the content tells them apart.
#[derive(PartialEq)]
struct Saved {
    at: SystemTime,
    content: Vec<u8>,
}

impl Saved {
    fn read(path: &Path) -> io::Result<Self> {
        Ok(Self { at: fs::metadata(path)?.modified()?, content: fs::read(path)? })
    }
}

impl FileWatch {
    pub fn listen(settings: Option<PathBuf>) -> io::Result<Self> {
        let known = settings.as_deref().map(Saved::read).transpose()?;
        Ok(Self { settings, known })
    }

    /// Reads the settings again whenever they were saved, until the server stops.
    pub async fn follow(self, reloader: Reloader, shutdown: CancellationToken) {
        shutdown.run_until_cancelled(self.follow_forever(&reloader)).await;
    }

    async fn follow_forever(mut self, reloader: &Reloader) {
        loop {
            tokio::time::sleep(CHECK_INTERVAL).await;
            reloader.reopen_moved_log();
            let Some(path) = &self.settings else {
                continue;
            };
            // Editors may remove the file for a moment while they save it.
            let current = Saved::read(path).ok();
            if current.is_some() && current != self.known {
                self.known = current;
                reloader.read_again(path);
            }
        }
    }
}

#[cfg(test)]
mod tests;
