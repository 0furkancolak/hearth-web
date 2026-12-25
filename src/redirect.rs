use std::sync::Arc;

use hyper::{Method, Request, Response, StatusCode};
use tokio_rustls::rustls::pki_types::ServerName;

use crate::{
    body::Body,
    certificate::CertificateStore,
    respond::{method_not_allowed, plain, redirect},
    router::requested_authority,
};

const HTTPS_PORT: u16 = 443;

/// The host names this server can prove to be.
pub enum OwnHosts {
    Certificates(Arc<CertificateStore>),
    Domains(Vec<String>),
}

impl OwnHosts {
    fn contains(&self, host: &str) -> bool {
        // An IPv6 address is bracketed in a URL but not in a certificate.
        let name = host.trim_start_matches('[').trim_end_matches(']');
        match self {
            Self::Certificates(store) => ServerName::try_from(name).is_ok_and(|name| store.covers(&name)),
            Self::Domains(domains) => domains.iter().any(|domain| domain.eq_ignore_ascii_case(name)),
        }
    }
}

/// Sends plain HTTP visitors to the same address on HTTPS.
pub struct HttpsRedirect {
    pub hosts: OwnHosts,
    pub https_port: u16,
}

impl HttpsRedirect {
    pub fn respond<B>(&self, request: &Request<B>) -> Response<Body> {
        if !matches!(*request.method(), Method::GET | Method::HEAD) {
            return method_not_allowed();
        }
        let Some(authority) = requested_authority(request) else {
            return plain(StatusCode::BAD_REQUEST);
        };
        // The host comes from the client, so redirecting to any host would be an open redirect.
        if !self.hosts.contains(authority.host()) {
            return plain(StatusCode::MISDIRECTED_REQUEST);
        }
        let target = request.uri().path_and_query().map_or("/", |target| target.as_str());
        redirect(StatusCode::MOVED_PERMANENTLY, &self.location(authority.host(), target))
    }

    fn location(&self, host: &str, target: &str) -> String {
        match self.https_port {
            HTTPS_PORT => format!("https://{host}{target}"),
            port => format!("https://{host}:{port}{target}"),
        }
    }
}

#[cfg(test)]
mod tests;
