use std::{fs, os::unix::fs::symlink, path::Path};

use super::{AuthSettings, Guard, hash_password};
use crate::{config::SiteOptions, request_path::RequestPath, site::Site};

/// A guard for `/` and `/Admin` and whether each path is under the more specific rule.
fn guard(directory: &Path) -> Guard {
    let users = directory.join("users");
    fs::write(&users, hash_password("bob", "x").unwrap()).unwrap();
    let rule = |path: &str| AuthSettings { path: path.to_owned().try_into().unwrap(), users: users.clone() };
    Guard::load(&[rule("/docs"), rule("/docs/Admin")]).unwrap()
}

#[test]
fn the_most_specific_path_wins_in_any_spelling() {
    let directory = tempfile::tempdir().unwrap();
    let guard = guard(directory.path());
    let depth = |url: &str| {
        guard.rule_for_path(&RequestPath::parse(url).unwrap()).map_or(0, |rule| rule.segments.len())
    };
    for (url, expected) in [
        ("/", 0),
        ("/docsx", 0),
        ("/docs", 1),
        ("/DOCS/%61", 1),
        ("/docs/administration", 1),
        ("//docs//admin/", 2),
        ("/docs/ADMIN/x/y", 2),
    ] {
        assert_eq!(depth(url), expected, "{url}");
    }
}

#[test]
fn files_are_judged_by_where_they_really_are() {
    let directory = tempfile::tempdir().unwrap();
    let guard = guard(directory.path());
    let root = directory.path().join("site");
    fs::create_dir_all(root.join("docs/Admin")).unwrap();
    fs::write(root.join("docs/Admin/secret"), "").unwrap();
    fs::write(root.join("open"), "").unwrap();
    symlink("docs/Admin", root.join("shortcut")).unwrap();
    symlink("docs/Admin/secret", root.join("link")).unwrap();
    let site = Site::open(&root, SiteOptions::default()).unwrap();
    let depth =
        |file| guard.rule_for_file(&site, Path::new(file)).unwrap().map_or(0, |rule| rule.segments.len());
    for (file, expected) in
        [("open", 0), (".", 0), ("docs", 1), ("docs/Admin/secret", 2), ("shortcut/secret", 2), ("link", 2)]
    {
        assert_eq!(depth(file), expected, "{file}");
    }
}
