use std::time::{Duration, UNIX_EPOCH};

use super::{Entry, Listing, readable_size};

fn entry(name: &str, is_directory: bool, length: u64) -> Entry {
    let modified = Some(UNIX_EPOCH + Duration::from_secs(1_000_000_000));
    Entry { name: name.to_owned(), is_directory, length, modified }
}

#[test]
fn escapes_names_in_text_and_links() {
    let entries = vec![entry("a:<&\"'>", true, 0)];
    let html = Listing { title: "/<x>".to_owned(), is_root: true, entries, is_shortened: false }.to_html();
    assert!(html.contains("<h1>/&lt;x&gt;</h1>"));
    assert!(html.contains(r#"<a href="a%3A%3C%26%22%27%3E/">a:&lt;&amp;&quot;&#39;&gt;/</a>"#), "{html}");
    assert!(!html.contains("../"));
}

#[test]
fn says_when_entries_are_missing() {
    let html =
        Listing { title: "/a".to_owned(), is_root: false, entries: vec![], is_shortened: true }.to_html();
    assert!(html.contains("Only 0 entries are shown") && html.contains("../"));
}

#[test]
fn shows_size_time_and_kind_without_external_parts() {
    let entries = vec![entry("photo.png", false, 1536), entry("docs", true, 4096)];
    let html = Listing { title: "/".to_owned(), is_root: true, entries, is_shortened: false }.to_html();
    assert!(html.contains("1.5 KiB") && !html.contains("4.0 KiB"), "{html}");
    assert!(html.contains("Sun, 09 Sep 2001 01:46:40 GMT"));
    assert!(html.contains('\u{1f5bc}') && html.contains('\u{1f4c1}'));
    for external in ["http:", "https:", "src=", "url(", "@import"] {
        assert!(!html.contains(external), "{external}");
    }
}

#[test]
fn sizes_are_readable() {
    let cases =
        [(0, "0 B"), (1023, "1023 B"), (1024, "1.0 KiB"), (5 << 30, "5.0 GiB"), (u64::MAX, "16384.0 PiB")];
    for (length, expected) in cases {
        assert_eq!(readable_size(length), expected);
    }
}
