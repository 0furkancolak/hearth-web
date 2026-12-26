use std::{
    fs::{DirBuilder, File},
    io,
    os::unix::fs::{DirBuilderExt, MetadataExt as _, OpenOptionsExt as _},
    path::{Path, PathBuf},
    process::Command,
};

use cap_std::fs::{Dir, MetadataExt, OpenOptions, OpenOptionsExt};
use tokio::signal::unix::{Signal, SignalKind, signal};

const OWNER_READS_AND_WRITES: u32 = 0o600;
const OWNER_ONLY: u32 = 0o700;

#[cfg(target_os = "macos")]
const OPENER: &str = "open";
#[cfg(not(target_os = "macos"))]
const OPENER: &str = "xdg-open";

/// Requests to end the program.
pub struct StopSignals {
    interrupt: Signal,
    terminate: Signal,
}

impl StopSignals {
    pub fn listen() -> io::Result<Self> {
        Ok(Self { interrupt: signal(SignalKind::interrupt())?, terminate: signal(SignalKind::terminate())? })
    }

    pub async fn next(&mut self) {
        tokio::select! {
            _ = self.interrupt.recv() => {}
            _ = self.terminate.recv() => {}
        }
    }
}

/// Tells files apart regardless of the names that lead to them.
#[derive(Clone, Copy, PartialEq)]
pub struct FileIdentity {
    device: u64,
    inode: u64,
}

impl FileIdentity {
    pub fn of_path(path: &Path) -> io::Result<Self> {
        let metadata = path.metadata()?;
        Ok(Self { device: metadata.dev(), inode: metadata.ino() })
    }

    pub fn beneath(directory: &Dir, path: &Path) -> io::Result<Self> {
        let metadata = directory.metadata(path)?;
        Ok(Self { device: metadata.dev(), inode: metadata.ino() })
    }
}

/// Options for a file that could turn out to be a FIFO. Regular files are unaffected by `O_NONBLOCK`.
pub fn never_blocking() -> OpenOptions {
    let mut options = OpenOptions::new();
    options.custom_flags(libc::O_NONBLOCK);
    options
}

/// Opens a log for appending. Visitors' addresses are nobody else's business.
pub fn open_private_log(path: &Path) -> io::Result<File> {
    File::options().append(true).create(true).mode(OWNER_READS_AND_WRITES).open(path)
}

/// Creates the missing directories of the path for the owner alone.
pub fn create_private_directory(path: &Path) -> io::Result<()> {
    DirBuilder::new().recursive(true).mode(OWNER_ONLY).create(path)
}

/// Whether the name stands for exactly the file that is stored under it.
pub fn can_name_a_file(_name: &str) -> bool {
    true
}

/// The path as people write it.
pub fn plain_spelling(canonical: PathBuf) -> PathBuf {
    canonical
}

pub fn browser_command(url: &str) -> Command {
    let mut command = Command::new(OPENER);
    command.arg(url);
    command
}
