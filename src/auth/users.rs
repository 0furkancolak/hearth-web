use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::Read,
    path::Path,
    sync::{Mutex, PoisonError},
};

use anyhow::{Context, anyhow, ensure};
use argon2::{Argon2, PasswordHasher, PasswordVerifier, password_hash::phc::PasswordHash};
use aws_lc_rs::{hmac, rand::SystemRandom};
use base64ct::{Base64, Encoding};
use hyper::{HeaderMap, header::AUTHORIZATION};
use tokio::sync::Semaphore;

const MAX_FILE_LENGTH: u64 = 1024 * 1024;
const MAX_CREDENTIALS_LENGTH: usize = 1024;
/// Checking a password takes about 20 MiB and tens of milliseconds on purpose, so guessing
/// visitors must not be able to start many checks at once.
static CHECKS: Semaphore = Semaphore::const_new(2);

/// Names with password hashes, read from a file.
pub struct Users {
    hashes: HashMap<String, String>,
    /// Checked for unknown names, so that the response time does not reveal which names exist.
    decoy: String,
    /// Tags of credentials that were right before. Browsers repeat them with every request.
    accepted: Mutex<HashSet<Vec<u8>>>,
    tag_key: hmac::Key,
}

impl Users {
    pub fn load(path: &Path) -> anyhow::Result<Self> {
        let describe = || format!("cannot use the password file {}", path.display());
        let mut text = String::new();
        let file = File::open(path).with_context(describe)?;
        file.take(MAX_FILE_LENGTH).read_to_string(&mut text).with_context(describe)?;
        Self::parse(&text).with_context(describe)
    }

    pub fn parse(text: &str) -> anyhow::Result<Self> {
        let mut hashes = HashMap::new();
        for (index, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            // The line is not repeated in the message because it may hold a plain password.
            let (name, hash) = parse_line(line).with_context(|| format!("line {}", index + 1))?;
            let is_new = hashes.insert(name.to_owned(), hash.to_owned()).is_none();
            ensure!(is_new, "line {}: the name appears twice", index + 1);
        }
        let decoy = hashes.values().next().context("it contains no users")?.clone();
        let tag_key = hmac::Key::generate(hmac::HMAC_SHA256, &SystemRandom::new())
            .map_err(|_| anyhow!("no random numbers available"))?;
        Ok(Self { hashes, decoy, accepted: Mutex::default(), tag_key })
    }

    pub async fn accept(&self, headers: &HeaderMap) -> bool {
        let Some(credentials) = Credentials::parse(headers) else {
            return false;
        };
        let tag = hmac::sign(&self.tag_key, credentials.text.as_bytes()).as_ref().to_vec();
        if self.accepted.lock().unwrap_or_else(PoisonError::into_inner).contains(&tag) {
            return true;
        }
        let is_right = self.check(credentials).await;
        if is_right {
            // Bounded by the number of users, as each has one right password.
            self.accepted.lock().unwrap_or_else(PoisonError::into_inner).insert(tag);
        }
        is_right
    }

    async fn check(&self, credentials: Credentials) -> bool {
        let known_hash = self.hashes.get(credentials.name());
        let is_known = known_hash.is_some();
        let hash = known_hash.unwrap_or(&self.decoy).clone();
        let Ok(permit) = CHECKS.acquire().await else {
            return false;
        };
        let matches = tokio::task::spawn_blocking(move || {
            // Moved in here because the check goes on even if the visitor leaves.
            let _permit = permit;
            PasswordHash::new(&hash)
                .is_ok_and(|hash| Argon2::default().verify_password(credentials.password(), &hash).is_ok())
        });
        matches.await.unwrap_or(false) && is_known
    }
}

fn parse_line(line: &str) -> anyhow::Result<(&str, &str)> {
    let (name, hash) = line.split_once(':').context("expected NAME:HASH")?;
    let parsed = PasswordHash::new(hash).ok().filter(|hash| hash.algorithm.as_str().starts_with("argon2"));
    ensure!(
        parsed.is_some_and(|hash| hash.hash.is_some()),
        "not an Argon2 hash; see `hearth-web hash-password`"
    );
    Ok((name, hash))
}

/// The decoded `name:password` of a request.
struct Credentials {
    text: String,
    name_length: usize,
}

impl Credentials {
    fn parse(headers: &HeaderMap) -> Option<Self> {
        let (scheme, encoded) = headers.get(AUTHORIZATION)?.to_str().ok()?.split_once(' ')?;
        if !scheme.eq_ignore_ascii_case("basic") {
            return None;
        }
        let mut buffer = [0; MAX_CREDENTIALS_LENGTH];
        let decoded = Base64::decode(encoded.trim(), &mut buffer).ok()?;
        let text = str::from_utf8(decoded).ok()?.to_owned();
        let name_length = text.find(':')?;
        Some(Self { text, name_length })
    }

    fn name(&self) -> &str {
        &self.text[..self.name_length]
    }

    fn password(&self) -> &[u8] {
        &self.text.as_bytes()[self.name_length + 1..]
    }
}

/// Refuses names that would break the password file.
pub fn check_name(name: &str) -> anyhow::Result<()> {
    let is_usable = !name.is_empty() && !name.starts_with('#') && name.trim() == name;
    ensure!(is_usable && !name.contains([':', '\n', '\r']), "the name {name:?} cannot be used");
    Ok(())
}

/// Builds a line for the password file.
pub fn hash_password(name: &str, password: &str) -> anyhow::Result<String> {
    check_name(name)?;
    ensure!(!password.is_empty(), "the password is empty");
    ensure!(name.len() + password.len() < MAX_CREDENTIALS_LENGTH, "the name or password is too long");
    let hash = Argon2::default().hash_password(password.as_bytes());
    let hash = hash.map_err(|error| anyhow!("cannot hash the password: {error}"))?;
    Ok(format!("{name}:{hash}"))
}

#[cfg(test)]
mod tests;
