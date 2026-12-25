use clap::Parser;
use rustls_acme::acme::{LETS_ENCRYPT_PRODUCTION_DIRECTORY, LETS_ENCRYPT_STAGING_DIRECTORY};

use super::Args;
use crate::config::{AcmeOptions, HiddenFiles, TlsMode};

const ACME: [&str; 4] = ["--acme-domain", "example.test", "--acme-cache", "cache"];

fn parse(arguments: &[&str]) -> Result<Args, clap::Error> {
    Args::try_parse_from([&["hearth-web"], arguments].concat())
}

fn acme_options(extra: &[&str]) -> AcmeOptions {
    let config = parse(&[&ACME, extra].concat()).unwrap().into_config().unwrap();
    match config.tls {
        TlsMode::Acme(options) => options,
        _ => panic!("expected ACME mode"),
    }
}

#[test]
fn defaults_to_plain_http_on_loopback() {
    let config = parse(&[]).unwrap().into_config().unwrap();
    assert!(config.listen.ip().is_loopback());
    assert!(matches!(config.tls, TlsMode::Off));
}

#[test]
fn hidden_files_are_served_only_on_request() {
    let hidden_files =
        |arguments| parse(arguments).unwrap().into_config().unwrap().sites[0].files.hidden_files;
    assert!(hidden_files(&[]) == HiddenFiles::Refuse);
    assert!(hidden_files(&["--serve-hidden"]) == HiddenFiles::Serve);
}

#[test]
fn acme_uses_staging_unless_production_is_requested() {
    assert_eq!(acme_options(&[]).directory_url, LETS_ENCRYPT_STAGING_DIRECTORY);
    assert_eq!(acme_options(&["--acme-production"]).directory_url, LETS_ENCRYPT_PRODUCTION_DIRECTORY);
}

#[test]
fn rejects_incomplete_or_conflicting_options() {
    let rejected: [&[&str]; 10] = [
        &["--cert", "c.pem"],
        &["--key", "k.pem"],
        &["--acme-domain", "example.test"],
        &["--acme-production"],
        &["--acme-email", "a@example.test"],
        &["--config", "a.toml", "--list"],
        &["--config", "a.toml", "site"],
        &["--max-connections", "0"],
        &["--max-connections", "18446744073709551615"],
        &["--cert", "c", "--key", "k", "--acme-domain", "example.test", "--acme-cache", "cache"],
    ];
    for arguments in rejected {
        assert!(parse(arguments).is_err(), "{arguments:?} should be rejected");
    }
}

#[test]
fn rejects_invalid_acme_values() {
    let rejected: [&[&str]; 3] = [
        &["--acme-domain", "*.example.test"],
        &["--acme-domain", "not a domain"],
        &["--acme-directory", "http://ca.test/directory"],
    ];
    for extra in rejected {
        let args = parse(&[&ACME, extra].concat()).unwrap();
        assert!(args.into_config().is_err(), "{extra:?} should be rejected");
    }
}
