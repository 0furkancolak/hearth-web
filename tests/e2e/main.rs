//! End-to-end tests. Everything runs on loopback with ports chosen by the system.

mod acme;
mod auth;
mod client;
mod commands;
mod compression;
mod files;
mod http2;
mod limits;
mod links;
mod listing;
mod live_reload;
mod pages;
mod process;
mod proxy;
mod redirect;
mod reload;
mod server;
mod settings;
mod system;
#[cfg(unix)]
mod terminal;
mod tls;
