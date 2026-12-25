use std::path::PathBuf;

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};

const ESCAPED_IN_SEGMENT: &AsciiSet = &NON_ALPHANUMERIC.remove(b'-').remove(b'.').remove(b'_').remove(b'~');

const ESCAPED_FOR_SERVICES: &AsciiSet = &ESCAPED_IN_SEGMENT
    .remove(b'!')
    .remove(b'$')
    .remove(b'&')
    .remove(b'\'')
    .remove(b'(')
    .remove(b')')
    .remove(b'*')
    .remove(b'+')
    .remove(b',')
    .remove(b';')
    .remove(b'=')
    .remove(b':')
    .remove(b'@');

#[derive(Debug, PartialEq)]
pub struct InvalidPath;

/// Reserved at the top level by RFC 8615 for files that are meant to be public.
const WELL_KNOWN: &str = ".well-known";

/// Characters that HFS+ skips when it compares names, so that `\u{200c}.env` opens `.env` there.
/// APFS and the usual file systems of Linux do not skip any.
fn is_skipped_by_hfs(character: char) -> bool {
    matches!(character, '\u{200c}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{206a}'..='\u{206f}' | '\u{feff}')
}

fn starts_with_dot(name: &str) -> bool {
    name.trim_start_matches(is_skipped_by_hfs).starts_with('.')
}

/// A decoded URL path that is known to contain only plain file names.
#[derive(Clone, Debug)]
pub struct RequestPath {
    segments: Vec<String>,
    has_trailing_slash: bool,
}

impl RequestPath {
    pub fn parse(url_path: &str) -> Result<Self, InvalidPath> {
        if !url_path.starts_with('/') {
            return Err(InvalidPath);
        }
        // Splitting before decoding keeps an encoded slash inside its segment, where it is rejected.
        let segments = url_path
            .split('/')
            .filter(|raw| !raw.is_empty())
            .map(decode_segment)
            .collect::<Result<_, _>>()?;
        Ok(Self { segments, has_trailing_slash: url_path.ends_with('/') })
    }

    /// Accepts a relative file name as typed by the operator, without percent-encoding.
    pub fn from_file_name(name: &str) -> Result<Self, InvalidPath> {
        let encoded: Vec<_> = name.split('/').map(escape_segment).collect();
        Self::parse(&format!("/{}", encoded.join("/")))
    }

    /// Joins names taken from paths that were parsed before.
    pub fn from_segments(segments: Vec<String>, has_trailing_slash: bool) -> Self {
        let has_trailing_slash = has_trailing_slash || segments.is_empty();
        Self { segments, has_trailing_slash }
    }

    pub fn segments(&self) -> &[String] {
        &self.segments
    }

    pub fn has_trailing_slash(&self) -> bool {
        self.has_trailing_slash
    }

    /// Whether any name starts with a dot, apart from a top-level `.well-known`.
    pub fn is_hidden(&self) -> bool {
        let public_prefix = usize::from(self.segments.first().is_some_and(|name| name == WELL_KNOWN));
        self.segments.iter().skip(public_prefix).any(|name| starts_with_dot(name))
    }

    pub fn is_root(&self) -> bool {
        self.segments.is_empty()
    }

    /// Whether an entry of this directory counts as hidden.
    pub fn is_hidden_child(&self, name: &str) -> bool {
        starts_with_dot(name) && !(self.is_root() && name == WELL_KNOWN)
    }

    /// Decoded form for people to read. It must be escaped before it is put into HTML.
    pub fn display(&self) -> String {
        format!("/{}", self.segments.join("/"))
    }

    /// Path relative to the served root; `.` for the root itself.
    pub fn relative(&self) -> PathBuf {
        if self.segments.is_empty() { PathBuf::from(".") } else { self.segments.iter().collect() }
    }

    /// URL of this path as a directory. It is rebuilt from the segments because echoing
    /// a request such as `//evil.test` would redirect the browser to another host.
    pub fn directory_url(&self) -> String {
        let mut url = String::from("/");
        for segment in &self.segments {
            url.push_str(&escape_segment(segment));
            url.push('/');
        }
        url
    }
}

/// Encodes a file name for a URL, including `:` and `/`, so it cannot be read as a scheme or a path.
pub fn escape_segment(name: &str) -> String {
    utf8_percent_encode(name, ESCAPED_IN_SEGMENT).to_string()
}

/// Like [`escape_segment`] but leaves everything a path may contain, since some services
/// treat `@` and `%40` differently.
pub fn escape_segment_leniently(name: &str) -> String {
    utf8_percent_encode(name, ESCAPED_FOR_SERVICES).to_string()
}

fn decode_segment(raw: &str) -> Result<String, InvalidPath> {
    let segment = percent_decode_str(raw).decode_utf8().map_err(|_| InvalidPath)?;
    let is_navigation = segment == "." || segment == "..";
    if is_navigation || segment.contains(['/', '\0']) {
        return Err(InvalidPath);
    }
    Ok(segment.into_owned())
}

#[cfg(test)]
mod tests;
