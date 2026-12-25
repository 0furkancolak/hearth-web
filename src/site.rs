use std::{
    fs::File,
    hash::{DefaultHasher, Hash, Hasher},
    io::{self, ErrorKind},
    os::unix::fs::MetadataExt as _,
    path::{Path, PathBuf},
    time::SystemTime,
};

use anyhow::{Context, ensure};
use cap_std::{
    ambient_authority,
    fs::{Dir, DirEntry, Metadata, MetadataExt, OpenOptions, OpenOptionsExt},
};

use hyper::{HeaderMap, header::HeaderValue};

use crate::{
    compression::{BY_PREFERENCE, Encoding},
    conditional::Validators,
    config::{CleanUrls, Directories, HiddenFiles, Precompressed, SiteOptions},
    listing::{Entry, Listing},
    request_path::RequestPath,
    send_file::requested_encoding,
};

const INDEX_FILE: &str = "index.html";
const NOT_FOUND_FILE: &str = "404.html";
/// Bounds the work and memory one listing can take.
const MAX_LISTED: usize = 10_000;
/// Bounds the work of one scan for changes.
const MAX_WATCHED: usize = 50_000;

/// The served directory. `Dir` resolves every path, including symlinks, beneath
/// its own handle, so a swapped symlink cannot escape between a check and an open.
pub struct Site {
    directory: Dir,
    root: PathBuf,
    hidden_files: HiddenFiles,
    directories: Directories,
    fallback: Option<RequestPath>,
    clean_urls: CleanUrls,
    precompressed: Precompressed,
    cache_control: HeaderValue,
}

pub struct OpenFile {
    /// Relative to the root.
    pub path: PathBuf,
    modified: SystemTime,
    pub file: File,
    pub length: u64,
    pub validators: Validators,
    pub content_type: String,
    /// Set when the file already holds compressed content of the given type.
    pub stored_as: Option<Encoding>,
    /// Whether another client may get a stored compressed copy instead.
    pub has_stored_encodings: bool,
}

pub enum Found {
    File(OpenFile),
    /// Nothing is there, but the application page takes over.
    Fallback(OpenFile),
    Listing {
        directory: PathBuf,
        listing: Listing,
    },
    /// A directory was requested without its trailing slash, which would break relative links.
    DirectoryWithoutSlash,
    /// Nothing is there; carries the custom error page if the site has one.
    Missing(Option<OpenFile>),
}

impl Found {
    /// Where the content comes from, relative to the root.
    pub fn location(&self) -> Option<&Path> {
        match self {
            Self::File(file) | Self::Fallback(file) | Self::Missing(Some(file)) => Some(&file.path),
            Self::Listing { directory, .. } => Some(directory),
            Self::DirectoryWithoutSlash | Self::Missing(None) => None,
        }
    }
}

/// Tells files apart regardless of the names that lead to them.
#[derive(Clone, Copy, PartialEq)]
pub struct FileIdentity {
    device: u64,
    inode: u64,
}

impl Site {
    pub fn open(root: &Path, options: SiteOptions) -> anyhow::Result<Self> {
        let describe = || format!("cannot serve {}", root.display());
        let mut site = Self {
            directory: Dir::open_ambient_dir(root, ambient_authority()).with_context(describe)?,
            root: root.canonicalize().with_context(describe)?,
            hidden_files: options.hidden_files,
            directories: options.directories,
            fallback: None,
            clean_urls: options.clean_urls,
            precompressed: options.precompressed,
            cache_control: options.cache_control,
        };
        if let Some(name) = options.fallback {
            site.fallback = Some(site.check_fallback(&name)?);
        }
        Ok(site)
    }

    /// The fallback goes through the same checks as a request, so it cannot expose anything new.
    fn check_fallback(&self, name: &str) -> anyhow::Result<RequestPath> {
        let path = RequestPath::from_file_name(name).ok().filter(|path| !self.is_refused(path));
        let is_file = |path: &RequestPath| matches!(self.look_up(path), Ok(Found::File(_)));
        path.filter(is_file)
            .with_context(|| format!("--fallback {name} is not a servable file in the served directory"))
    }

    pub fn cache_control(&self) -> &HeaderValue {
        &self.cache_control
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Refuses to start when a file holding a private key would be downloadable.
    /// The path does not have to exist yet.
    pub fn ensure_outside(&self, secret: &Path) -> anyhow::Result<()> {
        let resolved = resolve(secret).with_context(|| format!("cannot resolve {}", secret.display()))?;
        // Compared by identity, because macOS shows `/Users` as `/System/Volumes/Data/Users` too.
        let root = self.file_identity(Path::new("."))?;
        ensure!(
            !resolved.ancestors().any(|directory| identity_of(directory).is_ok_and(|found| found == root)),
            "{} is inside the served directory; move it elsewhere",
            secret.display()
        );
        Ok(())
    }

    pub fn find(&self, request: &RequestPath) -> io::Result<Found> {
        if self.is_refused(request) {
            return Ok(self.missing());
        }
        match self.look_up(request) {
            Err(error) if is_missing(&error) => {
                Ok(self.find_clean_url(request).map_or_else(|| self.fall_back(), Found::File))
            }
            outcome => outcome,
        }
    }

    fn find_clean_url(&self, request: &RequestPath) -> Option<OpenFile> {
        self.clean_url_file(request).and_then(|path| self.open_file(&path).ok())
    }

    fn clean_url_file(&self, request: &RequestPath) -> Option<PathBuf> {
        let is_candidate = self.clean_urls == CleanUrls::AddHtml && !request.has_trailing_slash();
        let mut path = request.relative().into_os_string();
        path.push(".html");
        is_candidate.then(|| path.into())
    }

    /// Identifies what a path stands for, if there is anything.
    pub fn identity(&self, request: &RequestPath) -> Option<FileIdentity> {
        let direct = self.file_identity(&request.relative()).ok();
        direct.or_else(|| self.file_identity(&self.clean_url_file(request)?).ok())
    }

    pub fn file_identity(&self, path: &Path) -> io::Result<FileIdentity> {
        let metadata = self.directory.metadata(path)?;
        Ok(FileIdentity { device: metadata.dev(), inode: metadata.ino() })
    }

    /// The file itself and the directories around it up to the root, with symlinks resolved.
    pub fn real_ancestors(&self, path: &Path) -> io::Result<Vec<PathBuf>> {
        let real = self.directory.canonicalize(path)?;
        let or_root = |path: &Path| if path.as_os_str().is_empty() { ".".into() } else { path.to_owned() };
        Ok(real.ancestors().map(or_root).collect())
    }

    /// Replaces the file with a stored compressed copy if the client accepts one.
    pub fn prefer_precompressed(&self, file: OpenFile, headers: &HeaderMap) -> OpenFile {
        if self.precompressed == Precompressed::Ignore {
            return file;
        }
        let mut copies: Vec<OpenFile> =
            BY_PREFERENCE.into_iter().filter_map(|encoding| self.open_copy(&file, encoding)).collect();
        let available: Vec<Encoding> = copies.iter().filter_map(|copy| copy.stored_as).collect();
        let wanted = requested_encoding(headers, &available);
        match copies.iter().position(|copy| copy.stored_as == wanted) {
            Some(position) => copies.swap_remove(position),
            None => OpenFile { has_stored_encodings: !available.is_empty(), ..file },
        }
    }

    fn open_copy(&self, original: &OpenFile, encoding: Encoding) -> Option<OpenFile> {
        let mut path = original.path.clone().into_os_string();
        path.push(".");
        path.push(encoding.file_extension());
        let copy = self.open_file(Path::new(&path)).ok()?;
        (copy.modified >= original.modified).then(|| OpenFile {
            content_type: original.content_type.clone(),
            stored_as: Some(encoding),
            has_stored_encodings: true,
            ..copy
        })
    }

    fn is_refused(&self, request: &RequestPath) -> bool {
        self.hidden_files == HiddenFiles::Refuse && request.is_hidden()
    }

    fn look_up(&self, request: &RequestPath) -> io::Result<Found> {
        let path = request.relative();
        let is_directory = self.directory.metadata(&path)?.is_dir();
        match (is_directory, request.has_trailing_slash()) {
            (true, true) => self.open_directory(request),
            (true, false) => Ok(Found::DirectoryWithoutSlash),
            (false, true) => Err(ErrorKind::NotFound.into()),
            (false, false) => self.open_file(&path).map(Found::File),
        }
    }

    fn open_directory(&self, request: &RequestPath) -> io::Result<Found> {
        match self.open_file(&request.relative().join(INDEX_FILE)) {
            Err(error) if is_missing(&error) && self.directories == Directories::List => {
                Ok(Found::Listing { directory: request.relative(), listing: self.list(request)? })
            }
            outcome => outcome.map(Found::File),
        }
    }

    fn list(&self, request: &RequestPath) -> io::Result<Listing> {
        let directory = self.directory.open_dir(request.relative())?;
        let mut entries = Vec::new();
        for item in directory.entries()? {
            // Names that are not UTF-8 are skipped because they cannot be requested either.
            let Ok(name) = item?.file_name().into_string() else {
                continue;
            };
            if self.hidden_files == HiddenFiles::Refuse && request.is_hidden_child(&name) {
                continue;
            }
            // Resolved from the root like a request, which leaves out links that lead outside.
            if let Ok(metadata) = self.directory.metadata(request.relative().join(&name)) {
                entries.push(Entry {
                    name,
                    is_directory: metadata.is_dir(),
                    length: metadata.len(),
                    modified: metadata.modified().ok().map(|time| time.into_std()),
                });
            }
            if entries.len() > MAX_LISTED {
                break;
            }
        }
        let is_shortened = entries.len() > MAX_LISTED;
        entries.truncate(MAX_LISTED);
        entries.sort_by(|a, b| b.is_directory.cmp(&a.is_directory).then_with(|| a.name.cmp(&b.name)));
        Ok(Listing { title: request.display(), is_root: request.is_root(), entries, is_shortened })
    }

    /// Changes when a servable file is added, removed or modified.
    pub fn fingerprint(&self) -> u64 {
        let mut fingerprint: u64 = 0;
        let mut remaining = MAX_WATCHED;
        let mut directories = vec![RequestPath::from_segments(Vec::new(), true)];
        while let Some(directory) = directories.pop() {
            // Directories may vanish or be unreadable, which only means there is nothing to watch.
            let Ok(entries) = self.directory.read_dir(directory.relative()) else {
                continue;
            };
            for entry in entries.flatten().take(remaining) {
                remaining -= 1;
                let Some(path) = self.visible_child(&directory, &entry) else {
                    continue;
                };
                // Links to directories are not followed because they can form circles.
                if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                    directories.push(path);
                } else if let Ok(metadata) = self.directory.metadata(path.relative()) {
                    // A sum does not depend on the order in which the system lists the entries.
                    fingerprint = fingerprint.wrapping_add(hash_file(&path, &metadata));
                }
            }
        }
        fingerprint
    }

    fn visible_child(&self, directory: &RequestPath, entry: &DirEntry) -> Option<RequestPath> {
        let name = entry.file_name().into_string().ok()?;
        let is_refused = self.hidden_files == HiddenFiles::Refuse && directory.is_hidden_child(&name);
        (!is_refused).then(|| {
            let segments = [directory.segments(), &[name]].concat();
            RequestPath::from_segments(segments, false)
        })
    }

    fn fall_back(&self) -> Found {
        match self.fallback.as_ref().map(|path| self.open_file(&path.relative())) {
            Some(Ok(file)) => Found::Fallback(file),
            _ => self.missing(),
        }
    }

    fn missing(&self) -> Found {
        Found::Missing(self.open_file(Path::new(NOT_FOUND_FILE)).ok())
    }

    fn open_file(&self, path: &Path) -> io::Result<OpenFile> {
        // Avoids touching devices and sockets; the check that counts is made on the opened file.
        if !self.directory.metadata(path)?.is_file() {
            return Err(ErrorKind::NotFound.into());
        }
        let file = self.open_without_blocking(path)?;
        let metadata = file.metadata()?;
        let modified = metadata.modified()?;
        Ok(OpenFile {
            path: path.to_owned(),
            modified,
            length: metadata.len(),
            validators: Validators::new(modified, metadata.len()),
            content_type: content_type(path),
            file,
            stored_as: None,
            has_stored_encodings: false,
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

fn identity_of(path: &Path) -> io::Result<FileIdentity> {
    let metadata = path.metadata()?;
    Ok(FileIdentity { device: metadata.dev(), inode: metadata.ino() })
}

fn hash_file(path: &RequestPath, metadata: &Metadata) -> u64 {
    let mut hasher = DefaultHasher::new();
    path.segments().hash(&mut hasher);
    metadata.len().hash(&mut hasher);
    if let Ok(modified) = metadata.modified() {
        modified.into_std().hash(&mut hasher);
    }
    hasher.finish()
}

fn is_missing(error: &io::Error) -> bool {
    matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory | ErrorKind::InvalidFilename)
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
