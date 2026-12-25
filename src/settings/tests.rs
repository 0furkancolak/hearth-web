use std::path::Path;

use super::Settings;
use crate::config::{Config, TlsMode};

fn read(text: &str) -> anyhow::Result<Config> {
    toml::from_str::<Settings>(text)?.into_config(Path::new("/etc/hearth"))
}

#[test]
fn a_site_needs_only_a_root() {
    let config = read("[[site]]\nroot = 'public'").unwrap();
    assert_eq!(config.listen, "127.0.0.1:8080".parse().unwrap());
    assert_eq!(config.sites[0].root, Path::new("/etc/hearth/public"));
    assert!(matches!(config.tls, TlsMode::Off));
}

#[test]
fn unusable_settings_are_rejected() {
    let site = "[[site]]\nroot = 'a'\n";
    let rejected = [
        String::new(),
        "listen = '8080'\n".to_owned() + site,
        "max_connections = 0\n".to_owned() + site,
        "max_connections = 70000\n".to_owned() + site,
        "typo = 1\n".to_owned() + site,
        "redirect_http = '127.0.0.1:80'\n".to_owned() + site,
        format!("{site}typo = 1"),
        format!("{site}hosts = ['not a host']"),
        format!("{site}cache_control = \"a\\nb\""),
        format!("[[certificate]]\ncert = 'a'\n{site}"),
        format!("[acme]\ndomains = []\ncache = 'c'\n{site}"),
        format!("[acme]\ndomains = ['*.a.test']\ncache = 'c'\n{site}"),
        format!("[acme]\ndomains = ['a.test']\ncache = 'c'\ndirectory = 'http://ca.test'\n{site}"),
        format!("[acme]\ndomains = ['a.test']\ncache = 'c'\n[[certificate]]\ncert = 'a'\nkey = 'b'\n{site}"),
    ];
    for text in rejected {
        assert!(read(&text).is_err(), "{text}");
    }
}
