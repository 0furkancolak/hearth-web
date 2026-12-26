use std::path::PathBuf;

use super::{browser_command, can_name_a_file, plain_spelling};

#[test]
fn names_with_a_second_meaning_are_refused() {
    let refused = [
        "a.txt::$DATA",
        "C:",
        "docs\\page.txt",
        "a.txt.",
        "a.txt ",
        "*",
        "a?",
        "a\u{1}",
        "NUL",
        "nul.txt",
        "Com1",
        "LPT\u{b9}.log",
        "conin$",
        "GIT~1",
        "INDEX~12.HTM",
    ];
    for name in refused {
        assert!(!can_name_a_file(name), "{name:?}");
    }
}

#[test]
fn ordinary_names_are_accepted() {
    for name in
        ["a.txt", ".env", "console", "COM", "com10", "nullable.js", "~1x", "file~", "long-name~1.html", "ç ü"]
    {
        assert!(can_name_a_file(name), "{name:?}");
    }
}

#[test]
fn canonical_paths_are_shown_without_their_prefix() {
    for (canonical, plain) in [
        (r"\\?\C:\site", r"C:\site"),
        (r"\\?\UNC\server\share\site", r"\\server\share\site"),
        (r"D:\site", r"D:\site"),
    ] {
        assert_eq!(plain_spelling(canonical.into()), PathBuf::from(plain));
    }
}

#[test]
fn the_browser_gets_the_address_as_one_argument() {
    let command = browser_command("http://127.0.0.1:8080/");
    assert_eq!(command.get_program(), "rundll32.exe");
    let arguments: Vec<_> = command.get_args().collect();
    assert_eq!(arguments, ["url.dll,FileProtocolHandler", "http://127.0.0.1:8080/"]);
}
