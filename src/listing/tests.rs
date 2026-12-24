use super::{Entry, Listing};

#[test]
fn escapes_names_in_text_and_links() {
    let entries = vec![Entry { name: "a:<&\"'>".to_owned(), is_directory: true }];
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
