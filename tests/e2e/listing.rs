use std::{fs, os::unix::fs::symlink};

use crate::{client::get, process::ServerProcess};

const LOOPBACK: &str = "127.0.0.1:0";

#[test]
fn directories_are_listed_only_on_request() {
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join("a.txt"), "a").unwrap();
    let without = ServerProcess::start(root.path(), LOOPBACK, &[]);
    assert_eq!(get(without.address, "/").status, 404);
    let with = ServerProcess::start(root.path(), LOOPBACK, &["--list"]);
    let page = get(with.address, "/");
    assert_eq!((page.status, page.header("content-type")), (200, Some("text/html; charset=utf-8")));
    assert!(page.text().contains(r#"<a href="a.txt">a.txt</a>"#), "{}", page.text());

    fs::write(root.path().join("index.html"), "home").unwrap();
    assert_eq!(get(with.address, "/").body, b"home");
}

#[test]
fn listed_names_cannot_inject_markup_or_schemes() {
    let root = tempfile::tempdir().unwrap();
    let names = ["<img src=x onerror=alert(1)>", "\"quoted\" & 'more'", "javascript:alert(1)", "50% ç?#.txt"];
    let directory = root.path().join("<b>");
    fs::create_dir(&directory).unwrap();
    for name in names {
        fs::write(directory.join(name), name).unwrap();
    }
    let server = ServerProcess::start(root.path(), LOOPBACK, &["--list"]);
    let page = get(server.address, "/%3Cb%3E/").text();
    for forbidden in ["<img", "<b>", "href=\"javascript:", "\"quoted\""] {
        assert!(!page.contains(forbidden), "{forbidden} in {page}");
    }
    let links: Vec<&str> =
        page.split("href=\"").skip(1).map(|rest| rest.split('"').next().unwrap()).collect();
    assert_eq!(links.len(), names.len() + 1, "one link per file and one to the parent");
    for link in links.iter().filter(|link| **link != "../") {
        let body = get(server.address, &format!("/%3Cb%3E/{link}")).body;
        assert!(names.contains(&std::str::from_utf8(&body).unwrap()), "{link}");
    }
}

#[test]
fn hidden_files_and_links_out_of_the_root_are_not_listed() {
    let parent = tempfile::tempdir().unwrap();
    let root = parent.path().join("site");
    fs::create_dir_all(root.join("docs")).unwrap();
    fs::create_dir(root.join(".git")).unwrap();
    fs::write(root.join(".env"), "").unwrap();
    symlink("..", root.join("outside")).unwrap();
    let server = ServerProcess::start(&root, LOOPBACK, &["--list"]);
    let page = get(server.address, "/").text();
    assert!(page.contains("docs/"));
    for unlisted in [".git", ".env", "outside"] {
        assert!(!page.contains(unlisted), "{unlisted} in {page}");
    }
    for target in ["/.git/", "/outside/", "/%2e%2e/"] {
        assert_ne!(get(server.address, target).status, 200, "{target}");
    }

    let open = ServerProcess::start(&root, LOOPBACK, &["--list", "--serve-hidden"]);
    assert!(get(open.address, "/").text().contains(".env"));
}
