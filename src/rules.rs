//! Path rules from the settings file: redirects, rewrites and extra headers.

use anyhow::{Context, Error, bail, ensure};
use hyper::{
    HeaderMap, StatusCode, Uri,
    header::{HeaderName, HeaderValue, STRICT_TRANSPORT_SECURITY},
};
use serde::Deserialize;

use crate::request_path::{RequestPath, escape_segment};

/// Headers that describe the message itself. Overriding them would corrupt responses.
const FORBIDDEN_HEADERS: [&str; 8] = [
    "connection",
    "content-encoding",
    "content-length",
    "content-range",
    "keep-alive",
    "te",
    "transfer-encoding",
    "upgrade",
];

/// `/a` matches that path, `/a/*` also everything below it. Written without percent-encoding.
#[derive(Clone, Debug, Deserialize)]
#[serde(try_from = "String")]
pub struct Pattern {
    segments: Vec<String>,
    covers_below: bool,
}

impl Pattern {
    pub fn everything() -> Self {
        Self { segments: Vec::new(), covers_below: true }
    }

    pub fn segments(&self) -> &[String] {
        &self.segments
    }

    /// The same pattern, always including everything below it.
    pub fn with_everything_below(self) -> Self {
        Self { covers_below: true, ..self }
    }

    pub fn matches(&self, path: &RequestPath) -> bool {
        self.rest_of(path).is_some()
    }

    /// The part of the path that `*` stands for, or `None` if the pattern does not match.
    pub fn rest_of<'a>(&self, path: &'a RequestPath) -> Option<&'a [String]> {
        let rest = path.segments().strip_prefix(self.segments.as_slice())?;
        (self.covers_below || rest.is_empty()).then_some(rest)
    }
}

impl TryFrom<String> for Pattern {
    type Error = Error;

    fn try_from(text: String) -> Result<Self, Error> {
        let (path, covers_below) = split_wildcard(&text)?;
        Ok(Self { segments: parse_segments(path, &text)?, covers_below })
    }
}

/// Splits `/a/*` into `/a` and `true`.
fn split_wildcard(text: &str) -> Result<(&str, bool), Error> {
    let (path, has_wildcard) = match text.strip_suffix("/*") {
        Some(path) => (path, true),
        None => (text, false),
    };
    ensure!(!path.contains('*'), "`*` is only allowed at the end of {text:?}, as in \"/docs/*\"");
    Ok((path, has_wildcard))
}

fn parse_segments(path: &str, text: &str) -> Result<Vec<String>, Error> {
    ensure!(text.starts_with('/'), "path {text:?} must start with \"/\"");
    let Ok(parsed) = RequestPath::from_file_name(path) else {
        bail!("path {text:?} must not contain \".\" or \"..\" parts");
    };
    Ok(parsed.segments().to_vec())
}

#[derive(Clone, Debug, Deserialize)]
#[serde(try_from = "RawRedirect")]
pub struct RedirectRule {
    from: Pattern,
    /// Everything up to and including the slash before `*`.
    to: String,
    appends_rest: bool,
    status: StatusCode,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRedirect {
    from: Pattern,
    to: String,
    #[serde(default = "permanent")]
    status: u16,
}

fn permanent() -> u16 {
    StatusCode::MOVED_PERMANENTLY.as_u16()
}

impl TryFrom<RawRedirect> for RedirectRule {
    type Error = Error;

    fn try_from(raw: RawRedirect) -> Result<Self, Error> {
        let (path, appends_rest) = split_wildcard(&raw.to)?;
        ensure!(!appends_rest || raw.from.covers_below, "\"to\" ends in `*`, so \"from\" must too");
        let is_local = raw.to.starts_with('/') && !raw.to.starts_with("//");
        let is_absolute = raw.to.starts_with("http://") || raw.to.starts_with("https://");
        ensure!(is_local || is_absolute, "redirect target {:?} must be a path or an http(s) URL", raw.to);
        let to = if appends_rest { format!("{path}/") } else { path.to_owned() };
        to.parse::<Uri>().with_context(|| format!("invalid redirect target {:?}", raw.to))?;
        ensure!(matches!(raw.status, 301 | 302 | 303 | 307 | 308), "{} is not a redirect status", raw.status);
        Ok(Self { from: raw.from, to, appends_rest, status: StatusCode::from_u16(raw.status)? })
    }
}

impl RedirectRule {
    pub fn status(&self) -> StatusCode {
        self.status
    }

    pub fn location(&self, path: &RequestPath, query: Option<&str>) -> Option<String> {
        let rest = self.from.rest_of(path)?;
        let mut location = self.to.clone();
        if self.appends_rest {
            // Escaped names joined by single slashes cannot change the host of the target.
            let names: Vec<_> = rest.iter().map(|name| escape_segment(name)).collect();
            location.push_str(&names.join("/"));
            if path.has_trailing_slash() && !rest.is_empty() {
                location.push('/');
            }
        }
        if let Some(query) = query.filter(|_| !self.to.contains('?')) {
            location.push('?');
            location.push_str(query);
        }
        Some(location)
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(try_from = "RawRewrite")]
pub struct RewriteRule {
    from: Pattern,
    to: Pattern,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRewrite {
    from: Pattern,
    to: Pattern,
}

impl TryFrom<RawRewrite> for RewriteRule {
    type Error = Error;

    fn try_from(raw: RawRewrite) -> Result<Self, Error> {
        ensure!(!raw.to.covers_below || raw.from.covers_below, "\"to\" ends in `*`, so \"from\" must too");
        Ok(Self { from: raw.from, to: raw.to })
    }
}

impl RewriteRule {
    pub fn apply(&self, path: &RequestPath) -> Option<RequestPath> {
        let rest = self.from.rest_of(path)?;
        let rest = if self.to.covers_below { rest } else { &[] };
        let has_trailing_slash = path.has_trailing_slash() && !rest.is_empty();
        Some(RequestPath::from_segments([&self.to.segments, rest].concat(), has_trailing_slash))
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(try_from = "RawHeader")]
pub struct HeaderRule {
    path: Pattern,
    name: HeaderName,
    value: HeaderValue,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawHeader {
    #[serde(default = "Pattern::everything")]
    path: Pattern,
    name: String,
    value: String,
}

impl TryFrom<RawHeader> for HeaderRule {
    type Error = Error;

    fn try_from(raw: RawHeader) -> Result<Self, Error> {
        let name: HeaderName =
            raw.name.parse().with_context(|| format!("invalid header name {:?}", raw.name))?;
        ensure!(!FORBIDDEN_HEADERS.contains(&name.as_str()), "header {name} is set by the server itself");
        let value = raw.value.parse().with_context(|| format!("invalid value for header {name}"))?;
        Ok(Self { path: raw.path, name, value })
    }
}

impl HeaderRule {
    pub fn apply(&self, path: &RequestPath, is_secure: bool, headers: &mut HeaderMap) {
        // RFC 6797 forbids announcing HSTS over plain HTTP.
        let is_misplaced = self.name == STRICT_TRANSPORT_SECURITY && !is_secure;
        if self.path.matches(path) && !is_misplaced {
            headers.insert(self.name.clone(), self.value.clone());
        }
    }
}

#[cfg(test)]
mod tests;
