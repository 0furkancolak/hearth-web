//! Small static file server with TLS and opt-in ACME certificates.

pub mod access_log;
pub mod acme;
mod activity;
pub mod auth;
mod body;
mod browser;
mod certificate;
pub mod cli;
pub mod command;
mod compression;
mod conditional;
pub mod config;
mod connection;
mod endpoint;
#[cfg(unix)]
pub mod file_limit;
#[cfg(windows)]
mod file_watch;
#[cfg(unix)]
mod hangup;
mod listing;
mod live_reload;
pub mod log;
mod platform;
pub mod proxy;
mod range;
mod redirect;
pub mod reload;
mod request_path;
mod respond;
mod router;
pub mod rules;
mod send_file;
pub mod server;
pub mod settings;
pub mod shutdown;
mod site;
mod tls;
mod virtual_host;
mod welcome;

#[cfg(windows)]
pub use file_watch::FileWatch as ReloadRequests;
#[cfg(unix)]
pub use hangup::Hangups as ReloadRequests;

#[cfg(test)]
#[path = "../tests/e2e/links.rs"]
mod links;
