mod owner_only;

use std::{
    fs::File,
    io::{self, ErrorKind},
    os::windows::fs::OpenOptionsExt as _,
    path::{Path, PathBuf},
    process::Command,
};

use cap_std::fs::{Dir, OpenOptions, OpenOptionsExt};
use tokio::signal::windows::{
    CtrlBreak, CtrlC, CtrlClose, CtrlLogoff, CtrlShutdown, ctrl_break, ctrl_c, ctrl_close, ctrl_logoff,
    ctrl_shutdown,
};
use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_BACKUP_SEMANTICS;
use winx::winapi_util::file::information;

pub use owner_only::open_private_log;

/// Names of devices, which Windows finds in every directory and with every extension.
const DEVICES: [&str; 6] = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"];
const NUMBERED_DEVICES: [&str; 2] = ["COM", "LPT"];
/// Longest name and extension of the short names that Windows invents, such as `GIT~1`.
const SHORT_NAME_LENGTH: usize = 8;
const SHORT_EXTENSION_LENGTH: usize = 3;

/// Requests to end the program. Windows sends them as events of the console.
pub struct StopSignals {
    interrupt: CtrlC,
    /// The only event that another program can send to this one alone.
    terminate: CtrlBreak,
    closed_window: CtrlClose,
    logoff: CtrlLogoff,
    shutdown: CtrlShutdown,
}

impl StopSignals {
    pub fn listen() -> io::Result<Self> {
        Ok(Self {
            interrupt: ctrl_c()?,
            terminate: ctrl_break()?,
            closed_window: ctrl_close()?,
            logoff: ctrl_logoff()?,
            shutdown: ctrl_shutdown()?,
        })
    }

    pub async fn next(&mut self) {
        tokio::select! {
            _ = self.interrupt.recv() => {}
            _ = self.terminate.recv() => {}
            _ = self.closed_window.recv() => {}
            _ = self.logoff.recv() => {}
            _ = self.shutdown.recv() => {}
        }
    }
}

/// Tells files apart regardless of the names that lead to them.
#[derive(Clone, Copy, PartialEq)]
pub struct FileIdentity {
    volume: u64,
    index: u64,
}

impl FileIdentity {
    pub fn of(file: &File) -> io::Result<Self> {
        let information = information(file)?;
        Ok(Self { volume: information.volume_serial_number(), index: information.file_index() })
    }

    pub fn of_path(path: &Path) -> io::Result<Self> {
        // The flag also allows directories, and no access is needed to look at the identity.
        Self::of(&File::options().access_mode(0).custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(path)?)
    }

    pub fn beneath(directory: &Dir, path: &Path) -> io::Result<Self> {
        let mut options = OpenOptions::new();
        options.access_mode(0).custom_flags(FILE_FLAG_BACKUP_SEMANTICS);
        Self::of(&directory.open_with(path, &options)?.into_std())
    }
}

/// Options for opening any file. Directories of Windows cannot hold pipes, so nothing blocks.
pub fn never_blocking() -> OpenOptions {
    OpenOptions::new()
}

/// Creates the missing directories of the path for the owner alone.
pub fn create_private_directory(path: &Path) -> io::Result<()> {
    if path.is_dir() {
        return Ok(());
    }
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        create_private_directory(parent)?;
    }
    match owner_only::create_directory(path) {
        Err(error) if error.kind() == ErrorKind::AlreadyExists && path.is_dir() => Ok(()),
        outcome => outcome,
    }
}

/// Whether the name stands for exactly the file that is stored under it. Windows has other
/// spellings that would lead around the checks for hidden and protected files.
pub fn can_name_a_file(name: &str) -> bool {
    let has_special_character =
        name.contains(|character: char| character.is_control() || "\\:*?\"<>|".contains(character));
    let loses_its_end = name.ends_with(['.', ' ']);
    !has_special_character && !loses_its_end && !is_device(name) && !looks_like_a_short_name(name)
}

fn is_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end_matches(' ').to_uppercase();
    let is_numbered = NUMBERED_DEVICES.iter().any(|device| {
        let number = stem.strip_prefix(device).unwrap_or_default();
        matches!(number, "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³")
    });
    is_numbered || DEVICES.contains(&stem.as_str())
}

/// `GIT~1` can stand for `.git`. A real file with such a name is refused as well.
fn looks_like_a_short_name(name: &str) -> bool {
    let (stem, extension) = name.split_once('.').unwrap_or((name, ""));
    let ends_with_number = stem
        .rsplit_once('~')
        .is_some_and(|(_, number)| !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit()));
    ends_with_number
        && stem.chars().count() <= SHORT_NAME_LENGTH
        && extension.chars().count() <= SHORT_EXTENSION_LENGTH
}

/// The path as people write it, without the prefix `\\?\` of canonical paths.
pub fn plain_spelling(canonical: PathBuf) -> PathBuf {
    let Some(text) = canonical.to_str() else {
        return canonical;
    };
    if let Some(share) = text.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{share}").into();
    }
    text.strip_prefix(r"\\?\").map(PathBuf::from).unwrap_or(canonical)
}

pub fn browser_command(url: &str) -> Command {
    // Unlike `start`, this needs no shell that would interpret the address.
    let mut command = Command::new("rundll32.exe");
    command.args(["url.dll,FileProtocolHandler", url]);
    command
}

#[cfg(test)]
mod tests;
