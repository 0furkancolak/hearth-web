//! The page that shows the contents of a directory. It has no external parts, and without
//! scripts it is still a complete table.

use std::{
    fmt::Write,
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use crate::request_path::escape_segment;

const STYLE: &str = include_str!("listing/page.css");
const SCRIPT: &str = include_str!("listing/page.js");
const SIZE_UNITS: [&str; 5] = ["KiB", "MiB", "GiB", "TiB", "PiB"];
/// Last second of the year 9999, the latest that can be written.
const LAST_HTTP_DATE: u64 = 253_402_300_799;
const UNIT_FACTOR: f64 = 1024.0;

pub struct Entry {
    pub name: String,
    pub is_directory: bool,
    pub length: u64,
    pub modified: Option<SystemTime>,
}

pub struct Listing {
    /// Decoded path shown as the title, such as `/docs`.
    pub title: String,
    pub is_root: bool,
    pub entries: Vec<Entry>,
    /// Set when the directory holds more entries than are shown.
    pub is_shortened: bool,
}

impl Listing {
    pub fn to_html(&self) -> String {
        let title = escape_html(&self.title);
        let mut html = format!(
            "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
             <meta name=\"viewport\" content=\"width=device-width\">\n<title>{title}</title>\n\
             <style>\n{STYLE}</style>\n</head>\n<body>\n<h1>{title}</h1>\n\
             <input type=\"search\" placeholder=\"Search\" aria-label=\"Search\" hidden>\n\
             <table>\n<thead><tr><th></th><th data-key=\"name\">Name</th><th data-key=\"size\">Size</th>\
             <th data-key=\"time\" class=\"time\">Modified</th></tr></thead>\n<tbody>\n"
        );
        if !self.is_root {
            html.push_str(
                "<tr class=\"parent\"><td>\u{1f4c1}</td><td class=\"name\"><a href=\"../\">../</a></td>\
                 <td></td><td class=\"time\"></td></tr>\n",
            );
        }
        for entry in &self.entries {
            entry.write_html(&mut html);
        }
        html.push_str("</tbody>\n</table>\n");
        if self.is_shortened {
            // Writing to a string cannot fail.
            let _ = writeln!(html, "<p>Only {} entries are shown.</p>", self.entries.len());
        }
        let _ = write!(html, "<script>\n{SCRIPT}</script>\n</body>\n</html>\n");
        html
    }
}

impl Entry {
    fn write_html(&self, html: &mut String) {
        let (slash, marker) = if self.is_directory { ("/", " data-directory") } else { ("", "") };
        let (link, name) = (escape_segment(&self.name), escape_html(&self.name));
        let (icon, length) = (self.icon(), self.length);
        let size = if self.is_directory { String::new() } else { readable_size(length) };
        let seconds = self.modified.and_then(|time| time.duration_since(UNIX_EPOCH).ok());
        let seconds = seconds.map_or(0, |since| since.as_secs());
        let time = self.modified.map_or_else(String::new, |_| {
            format!("<time data-seconds=\"{seconds}\">{}</time>", readable_time(seconds))
        });
        let _ = writeln!(
            html,
            "<tr data-size=\"{length}\" data-time=\"{seconds}\"{marker}><td>{icon}</td>\
             <td class=\"name\"><a href=\"{link}{slash}\">{name}{slash}</a></td>\
             <td class=\"size\">{size}</td><td class=\"time\">{time}</td></tr>"
        );
    }

    fn icon(&self) -> char {
        const FOLDER: char = '\u{1f4c1}';
        const PICTURE: char = '\u{1f5bc}';
        const FILM: char = '\u{1f3ac}';
        const NOTE: char = '\u{1f3b5}';
        const TEXT: char = '\u{1f4dd}';
        const PACKAGE: char = '\u{1f4e6}';
        const PAGE: char = '\u{1f4c4}';
        if self.is_directory {
            return FOLDER;
        }
        let mime = mime_guess::from_path(Path::new(&self.name)).first_or_octet_stream();
        match (mime.type_().as_str(), mime.subtype().as_str()) {
            ("image", _) => PICTURE,
            ("video", _) => FILM,
            ("audio", _) => NOTE,
            ("text", _) | (_, "json" | "javascript" | "xml") => TEXT,
            (_, "zip" | "gzip" | "x-tar" | "x-7z-compressed" | "x-bzip2" | "x-xz" | "zstd") => PACKAGE,
            _ => PAGE,
        }
    }
}

/// UTC, as the server cannot know where the visitor is; the script shows local time.
fn readable_time(seconds: u64) -> String {
    httpdate::fmt_http_date(UNIX_EPOCH + Duration::from_secs(seconds.min(LAST_HTTP_DATE)))
}

fn readable_size(length: u64) -> String {
    let mut size = length as f64;
    let mut unit = None;
    for name in SIZE_UNITS {
        if size < UNIT_FACTOR {
            break;
        }
        size /= UNIT_FACTOR;
        unit = Some(name);
    }
    unit.map_or_else(|| format!("{length} B"), |unit| format!("{size:.1} {unit}"))
}

fn escape_html(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            other => escaped.push(other),
        }
    }
    escaped
}

#[cfg(test)]
mod tests;
