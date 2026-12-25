//! Basic authentication for parts of a site.

mod users;

use std::{
    io,
    path::{Path, PathBuf},
    sync::Arc,
};

use hyper::{
    HeaderMap, Response, StatusCode,
    header::{HeaderValue, WWW_AUTHENTICATE},
};
use serde::Deserialize;

pub use users::{Users, check_name, hash_password};

use crate::{body::Body, request_path::RequestPath, respond::plain, rules::Pattern, site::Site};

const CHALLENGE: HeaderValue = HeaderValue::from_static("Basic realm=\"hearth-web\", charset=\"UTF-8\"");

/// Asks for a password at a path and everything below it.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuthSettings {
    pub path: Pattern,
    /// File with one `name:hash` per line.
    pub users: PathBuf,
}

pub struct ProtectedPath {
    /// Lower case, because macOS usually finds a file under any spelling of its name.
    segments: Vec<String>,
    path: RequestPath,
    users: Users,
}

/// The protected parts of one site.
pub struct Guard {
    /// The most specific path comes first and decides alone.
    rules: Vec<Arc<ProtectedPath>>,
}

impl Guard {
    pub fn load(settings: &[AuthSettings]) -> anyhow::Result<Self> {
        let mut rules = Vec::new();
        for rule in settings {
            let users = Users::load(&rule.users)?;
            let path = RequestPath::from_segments(rule.path.segments().to_vec(), false);
            rules.push(Arc::new(ProtectedPath { segments: lower_case(path.segments()), path, users }));
        }
        rules.sort_by_key(|rule| std::cmp::Reverse(rule.segments.len()));
        Ok(Self { rules })
    }

    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    pub fn rule_for_path(&self, path: &RequestPath) -> Option<Arc<ProtectedPath>> {
        let segments = lower_case(path.segments());
        self.rules.iter().find(|rule| segments.starts_with(&rule.segments)).cloned()
    }

    /// Finds the rule by where a file really is, which also covers symlinks and other spellings
    /// that lead into a protected directory.
    pub fn rule_for_file(&self, site: &Site, file: &Path) -> io::Result<Option<Arc<ProtectedPath>>> {
        if self.is_empty() {
            return Ok(None);
        }
        let protected: Vec<_> = self.rules.iter().map(|rule| site.identity(&rule.path)).collect();
        for directory in site.real_ancestors(file)? {
            let identity = Some(site.file_identity(&directory)?);
            if let Some(index) = protected.iter().position(|candidate| *candidate == identity) {
                return Ok(Some(self.rules[index].clone()));
            }
        }
        Ok(None)
    }
}

impl ProtectedPath {
    /// Returns the answer for visitors without valid credentials as an error.
    pub async fn admit(&self, headers: &HeaderMap) -> Result<(), Response<Body>> {
        if self.users.accept(headers).await {
            return Ok(());
        }
        let mut response = plain(StatusCode::UNAUTHORIZED);
        response.headers_mut().insert(WWW_AUTHENTICATE, CHALLENGE);
        Err(response)
    }
}

fn lower_case(segments: &[String]) -> Vec<String> {
    segments.iter().map(|segment| segment.to_lowercase()).collect()
}

#[cfg(test)]
mod tests;
