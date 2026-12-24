use std::{
    fs::File,
    io::{self, ErrorKind},
    path::{Path, PathBuf},
};

use anyhow::{Context, ensure};
use cap_std::{
    ambient_authority,
    fs::{Dir, OpenOptions, OpenOptionsExt},
};

use crate::{conditional::Validators, config::HiddenFiles, request_path::RequestPath};

const INDEX_FILE: &str = "index.html";

/// The served directory. `Dir` resolves every path, including symlinks, beneath
/// its own handle, so a swapped symlink cannot escape between a check and an open.
pub struct Site {
    directory: Dir,
    root: PathBuf,
    hidden_files: HiddenFiles,
}

pub struct OpenFile {
    pub file: File,
    pub length: u64,
    pub validators: Validators,
    pub content_type: String,
}

pub enum Found {
    File(OpenFile),
    /// A directory was requested without its trailing slash, which would break relative links.
    DirectoryWithoutSlash,
}

impl Site {
    pub fn open(root: &Path, hidden_files: HiddenFiles) -> anyhow::Result<Self> {
        let describe = || format!("cannot serve {}", root.display());
        let directory = Dir::open_ambient_dir(root, ambient_authority()).with_context(describe)?;
        Ok(Self { directory, root: root.canonicalize().with_context(describe)?, hidden_files })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Refuses to start when a file holding a private key would be downloadable.
    /// The path does not have to exist yet.
    pub fn ensure_outside(&self, secret: &Path) -> anyhow::Result<()> {
        let resolved = resolve(secret).with_context(|| format!("cannot resolve {}", secret.display()))?;
        ensure!(
            !resolved.starts_with(&self.root),
            "{} is inside the served directory; move it elsewhere",
            secret.display()
        );
        Ok(())
    }

    pub fn find(&self, request: &RequestPath) -> io::Result<Found> {
        if self.hidden_files == HiddenFiles::Refuse && request.is_hidden() {
            return Err(ErrorKind::NotFound.into());
        }
        let path = request.relative();
        let is_directory = self.directory.metadata(&path)?.is_dir();
        match (is_directory, request.has_trailing_slash()) {
            (true, true) => self.open_file(&path.join(INDEX_FILE)).map(Found::File),
            (true, false) => Ok(Found::DirectoryWithoutSlash),
            (false, true) => Err(ErrorKind::NotFound.into()),
            (false, false) => self.open_file(&path).map(Found::File),
        }
    }

    fn open_file(&self, path: &Path) -> io::Result<OpenFile> {
        // Avoids touching devices and sockets; the check that counts is made on the opened file.
        if !self.directory.metadata(path)?.is_file() {
            return Err(ErrorKind::NotFound.into());
        }
        let file = self.open_without_blocking(path)?;
        let metadata = file.metadata()?;
        Ok(OpenFile {
            length: metadata.len(),
            validators: Validators::new(metadata.modified()?, metadata.len()),
            content_type: content_type(path),
            file,
        })
    }

    /// A path can turn into a FIFO after it was checked, and a plain open would then wait
    /// forever for a writer. Regular files are unaffected by `O_NONBLOCK`.
    fn open_without_blocking(&self, path: &Path) -> io::Result<File> {
        let mut options = OpenOptions::new();
        options.read(true).custom_flags(libc::O_NONBLOCK);
        let file = self.directory.open_with(path, &options)?.into_std();
        if !file.metadata()?.is_file() {
            return Err(ErrorKind::NotFound.into());
        }
        Ok(file)
    }
}

/// Like `canonicalize`, but accepts a path whose last parts are still to be created.
fn resolve(path: &Path) -> io::Result<PathBuf> {
    match path.canonicalize() {
        Err(error) if error.kind() == ErrorKind::NotFound => {
            // There is no name when the missing part ends in `..`, whose meaning is unknown until it exists.
            let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
                return Err(error);
            };
            let parent = if parent.as_os_str().is_empty() { Path::new(".") } else { parent };
            Ok(resolve(parent)?.join(name))
        }
        outcome => outcome,
    }
}

fn content_type(path: &Path) -> String {
    let mime = mime_guess::from_path(path).first_or_octet_stream();
    if mime.type_() == mime_guess::mime::TEXT { format!("{mime}; charset=utf-8") } else { mime.to_string() }
}

#[cfg(test)]
mod tests;
