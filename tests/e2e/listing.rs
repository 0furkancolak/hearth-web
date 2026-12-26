use std::fs;

use crate::{client::get, links::symlink, process::ServerProcess};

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

/// Lists a directory with such files and follows every link.
fn listing_of(directory_name: &str, names: &[&str]) -> String {
    let root = tempfile::tempdir().unwrap();
    let directory = root.path().join(directory_name);
    fs::create_dir(&directory).unwrap();
    for name in names {
        fs::write(directory.join(name), name).unwrap();
    }
    let url: String = directory_name.bytes().map(|byte| format!("%{byte:02X}")).collect();
    let server = ServerProcess::start(root.path(), LOOPBACK, &["--list"]);
    let page = get(server.address, &format!("/{url}/")).text();
    let links: Vec<&str> =
        page.split("href=\"").skip(1).map(|rest| rest.split('"').next().unwrap()).collect();
    assert_eq!(links.len(), names.len() + 1, "one link per file and one to the parent");
    for link in links.iter().filter(|link| **link != "../") {
        let body = get(server.address, &format!("/{url}/{link}")).body;
        assert!(names.contains(&std::str::from_utf8(&body).unwrap()), "{link}");
    }
    page
}

#[test]
#[cfg(unix)]
fn listed_names_cannot_inject_markup_or_schemes() {
    let names = ["<img src=x onerror=alert(1)>", "\"quoted\" & 'more'", "javascript:alert(1)", "50% ç?#.txt"];
    let page = listing_of("<b>", &names);
    for forbidden in ["<img", "<b>", "href=\"javascript:", "\"quoted\""] {
        assert!(!page.contains(forbidden), "{forbidden} in {page}");
    }
}

/// Windows allows no names with `<`, `>`, `"`, `:` or `?`.
#[test]
fn listed_names_are_escaped() {
    let page = listing_of("a & b", &["&lt;b&gt; & 'more'", "50% ç#.txt"]);
    assert!(page.contains("&amp;lt;b&amp;gt; &amp; "), "{page}");
}

#[test]
fn hidden_files_and_links_out_of_the_root_are_not_listed() {
    let parent = tempfile::tempdir().unwrap();
    let root = parent.path().join("site");
    fs::create_dir_all(root.join("docs")).unwrap();
    fs::create_dir(root.join(".git")).unwrap();
    fs::write(root.join(".env"), "").unwrap();
    symlink("..", root.join("outside"));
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
