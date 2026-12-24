use std::path::PathBuf;

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};

const ESCAPED_IN_SEGMENT: &AsciiSet = &NON_ALPHANUMERIC.remove(b'-').remove(b'.').remove(b'_').remove(b'~');

#[derive(Debug, PartialEq)]
pub struct InvalidPath;

/// Reserved at the top level by RFC 8615 for files that are meant to be public.
const WELL_KNOWN: &str = ".well-known";

/// A decoded URL path that is known to contain only plain file names.
#[derive(Debug)]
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

    pub fn has_trailing_slash(&self) -> bool {
        self.has_trailing_slash
    }

    /// Whether any name starts with a dot, apart from a top-level `.well-known`.
    pub fn is_hidden(&self) -> bool {
        let public_prefix = usize::from(self.segments.first().is_some_and(|name| name == WELL_KNOWN));
        self.segments.iter().skip(public_prefix).any(|name| name.starts_with('.'))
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
            url.extend(utf8_percent_encode(segment, ESCAPED_IN_SEGMENT));
            url.push('/');
        }
        url
    }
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
