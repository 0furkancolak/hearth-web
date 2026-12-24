use std::time::{Duration, SystemTime, UNIX_EPOCH};

use hyper::{
    HeaderMap,
    header::{HeaderName, IF_MODIFIED_SINCE, IF_NONE_MATCH, IF_RANGE},
};

/// First second of the year 10000, which an HTTP date cannot express.
const HTTP_DATE_LIMIT: Duration = Duration::from_secs(253_402_300_800);

/// Values that identify one version of a file.
pub struct Validators {
    pub etag: String,
    /// Whole seconds, or `None` when the time cannot be written as an HTTP date.
    pub last_modified: Option<SystemTime>,
}

impl Validators {
    pub fn new(modified: SystemTime, length: u64) -> Self {
        Self { etag: etag(modified, length), last_modified: http_time(modified) }
    }

    pub fn is_not_modified(&self, headers: &HeaderMap) -> bool {
        if headers.contains_key(IF_NONE_MATCH) {
            return self.matches_any_etag(headers);
        }
        match (self.last_modified, date_header(headers, IF_MODIFIED_SINCE)) {
            (Some(modified), Some(since)) => modified <= since,
            _ => false,
        }
    }

    /// Whether a `Range` header may be honoured, that is, `If-Range` is absent or names this version.
    pub fn allows_range(&self, headers: &HeaderMap) -> bool {
        let Some(value) = headers.get(IF_RANGE) else {
            return true;
        };
        let matches_date =
            self.last_modified.is_some_and(|time| date_header(headers, IF_RANGE) == Some(time));
        value.as_bytes() == self.etag.as_bytes() || matches_date
    }

    fn matches_any_etag(&self, headers: &HeaderMap) -> bool {
        headers
            .get_all(IF_NONE_MATCH)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .flat_map(|value| value.split(','))
            .map(str::trim)
            .any(|candidate| candidate == "*" || candidate.trim_start_matches("W/") == self.etag)
    }
}

fn etag(modified: SystemTime, length: u64) -> String {
    match modified.duration_since(UNIX_EPOCH) {
        Ok(after) => format!("\"{:x}-{length:x}\"", after.as_nanos()),
        Err(before) => format!("\"-{:x}-{length:x}\"", before.duration().as_nanos()),
    }
}

fn http_time(time: SystemTime) -> Option<SystemTime> {
    let since_epoch = time.duration_since(UNIX_EPOCH).ok()?;
    (since_epoch < HTTP_DATE_LIMIT).then(|| UNIX_EPOCH + Duration::from_secs(since_epoch.as_secs()))
}

fn date_header(headers: &HeaderMap, name: HeaderName) -> Option<SystemTime> {
    httpdate::parse_http_date(headers.get(name)?.to_str().ok()?).ok()
}

#[cfg(test)]
mod tests;
