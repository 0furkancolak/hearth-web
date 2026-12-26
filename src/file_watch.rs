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
    /// When the settings in use were saved.
    known: Option<SystemTime>,
}

impl FileWatch {
    pub fn listen(settings: Option<PathBuf>) -> io::Result<Self> {
        let known = settings.as_deref().map(saved_at).transpose()?;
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
            eprintln!("watch {} {:?} known {:?}", path.display(), saved_at(path), self.known);
            if let Ok(saved) = saved_at(path)
                && self.known != Some(saved)
            {
                self.known = Some(saved);
                reloader.read_again(path);
            }
        }
    }
}

fn saved_at(path: &Path) -> io::Result<SystemTime> {
    fs::metadata(path)?.modified()
}
