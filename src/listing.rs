use std::fmt::Write;

use crate::request_path::escape_segment;

pub struct Entry {
    pub name: String,
    pub is_directory: bool,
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
            "<!doctype html>\n<html>\n<head><meta charset=\"utf-8\"><title>{title}</title></head>\n\
             <body>\n<h1>{title}</h1>\n<ul>\n"
        );
        if !self.is_root {
            html.push_str("<li><a href=\"../\">../</a></li>\n");
        }
        for entry in &self.entries {
            entry.write_html(&mut html);
        }
        html.push_str("</ul>\n");
        if self.is_shortened {
            let _ = writeln!(html, "<p>Only {} entries are shown.</p>", self.entries.len());
        }
        html.push_str("</body>\n</html>\n");
        html
    }
}

impl Entry {
    fn write_html(&self, html: &mut String) {
        let slash = if self.is_directory { "/" } else { "" };
        let (link, name) = (escape_segment(&self.name), escape_html(&self.name));
        // Writing to a string cannot fail.
        let _ = writeln!(html, "<li><a href=\"{link}{slash}\">{name}{slash}</a></li>");
    }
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
