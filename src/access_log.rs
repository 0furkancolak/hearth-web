//! One line per response, on standard output or in a file.

use std::{
    fs::File,
    io::{self, Write},
    net::IpAddr,
    path::PathBuf,
    sync::{Arc, Mutex, PoisonError},
    time::{Instant, SystemTime, UNIX_EPOCH},
};

use anyhow::Context;
use clap::ValueEnum;
use hyper::Request;
use serde::{Deserialize, Serialize};

#[cfg(windows)]
use crate::platform::FileIdentity;
use crate::{log, platform::open_private_log, router::requested_authority};

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum LogFormat {
    #[default]
    Text,
    Json,
}

#[derive(Clone, Default, PartialEq)]
pub struct AccessLogOptions {
    pub format: LogFormat,
    /// Standard output if there is none.
    pub file: Option<PathBuf>,
}

pub struct AccessLog {
    format: LogFormat,
    file: Option<LogFile>,
}

struct LogFile {
    path: PathBuf,
    state: Mutex<State>,
}

struct State {
    file: File,
    /// A full disk is reported once instead of for every request.
    has_failed: bool,
}

impl AccessLog {
    pub fn open(options: AccessLogOptions) -> anyhow::Result<Self> {
        let open = |path: PathBuf| {
            let file =
                open_private_log(&path).with_context(|| format!("cannot write to {}", path.display()))?;
            anyhow::Ok(LogFile { path, state: Mutex::new(State { file, has_failed: false }) })
        };
        Ok(Self { format: options.format, file: options.file.map(open).transpose()? })
    }

    /// Continues in a new file after the current one was moved away, as `logrotate` does.
    pub fn reopen(&self) {
        let Some(log) = &self.file else {
            return;
        };
        match open_private_log(&log.path) {
            Ok(file) => {
                *log.state.lock().unwrap_or_else(PoisonError::into_inner) = State { file, has_failed: false }
            }
            Err(error) => log::error(format_args!("cannot reopen {}: {error}", log.path.display())),
        }
    }

    /// Notices a rotation without being told, because Windows has no signal for it.
    #[cfg(windows)]
    pub fn reopen_if_moved(&self) {
        let Some(log) = &self.file else {
            return;
        };
        let written = FileIdentity::of(&log.state.lock().unwrap_or_else(PoisonError::into_inner).file);
        let expected = FileIdentity::of_path(&log.path);
        if written.ok() != expected.ok() {
            self.reopen();
        }
    }

    fn write(&self, entry: &Entry) {
        let line = match self.format {
            LogFormat::Text => entry.to_text(),
            LogFormat::Json => entry.to_json(),
        };
        match &self.file {
            Some(file) => file.write_line(line + "\n"),
            None => log::info(format_args!("{line}")),
        }
    }
}

impl LogFile {
    fn write_line(&self, line: String) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        // One call per line, so that lines stay whole even if two processes share the file.
        let outcome = state.file.write_all(line.as_bytes());
        if let Err(error) = &outcome
            && !state.has_failed
        {
            log::error(format_args!("cannot write to {}: {error}", self.path.display()));
        }
        state.has_failed = outcome.is_err();
    }
}

/// What is known about a request. The query is left out because it may carry tokens.
#[derive(Serialize)]
pub struct Entry {
    /// Seconds since 1970.
    time: f64,
    address: IpAddr,
    host: Option<String>,
    method: String,
    path: String,
    protocol: String,
    status: u16,
    /// Length of the body as far as it was sent.
    bytes: u64,
    duration_ms: f64,
    #[serde(skip)]
    started: Instant,
}

impl Entry {
    pub fn begin<B>(request: &Request<B>, address: IpAddr) -> Self {
        let time = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        Self {
            time: time.as_secs_f64(),
            address,
            host: requested_authority(request).map(|authority| authority.host().to_owned()),
            method: request.method().to_string(),
            path: request.uri().path().to_owned(),
            protocol: format!("{:?}", request.version()),
            status: 0,
            bytes: 0,
            duration_ms: 0.0,
            started: Instant::now(),
        }
    }

    fn to_text(&self) -> String {
        let Self { address, method, path, status, .. } = self;
        format!("{address} {method} {path} {status}")
    }

    fn to_json(&self) -> String {
        // Text and numbers can always be written as JSON.
        serde_json::to_string(self).unwrap_or_default()
    }
}

/// Writes the entry when the response is over, however it ends.
pub struct PendingEntry {
    entry: Entry,
    log: Arc<AccessLog>,
}

impl PendingEntry {
    pub fn new(entry: Entry, status: u16, log: Arc<AccessLog>) -> Self {
        Self { entry: Entry { status, ..entry }, log }
    }

    pub fn add_bytes(&mut self, count: usize) {
        self.entry.bytes += count as u64;
    }
}

impl Drop for PendingEntry {
    fn drop(&mut self) {
        self.entry.duration_ms = self.entry.started.elapsed().as_secs_f64() * 1000.0;
        self.log.write(&self.entry);
    }
}

#[cfg(test)]
mod tests;
