//! Symbolic links on every system. On Windows they need administrator rights or the developer mode.

use std::path::Path;

#[cfg(unix)]
pub fn symlink(target: impl AsRef<Path>, link: impl AsRef<Path>) {
    std::os::unix::fs::symlink(target, link).unwrap();
}

#[cfg(windows)]
pub fn symlink(target: impl AsRef<Path>, link: impl AsRef<Path>) {
    use std::os::windows::fs::{symlink_dir, symlink_file};

    // A link with a relative target only works with backslashes.
    let target: std::path::PathBuf = target.as_ref().components().collect();
    let link = link.as_ref();
    let leads_to_directory = link.parent().unwrap().join(&target).is_dir();
    if leads_to_directory { symlink_dir(target, link) } else { symlink_file(target, link) }.unwrap();
}
