use std::{collections::HashSet, path::Path, sync::Arc};

use anyhow::ensure;
use hyper::{
    Request, Response, StatusCode,
    body::Incoming,
    header::{CACHE_CONTROL, HOST, HeaderValue, X_CONTENT_TYPE_OPTIONS},
    http::uri::Authority,
};

use crate::{
    body::Body,
    config::{SiteConfig, Timeouts},
    proxy::{Proxied, Visitor},
    redirect::HttpsRedirect,
    reload::SharedRouter,
    respond::plain,
    site::Site,
    virtual_host::VirtualHost,
};

/// What a listening address offers.
#[derive(Clone)]
pub enum Service {
    Sites(Arc<SharedRouter>),
    HttpsRedirect(Arc<HttpsRedirect>),
}

impl Service {
    /// Answers one request. Failures become status codes, so this never returns an error.
    pub async fn respond(
        &self,
        request: Request<Incoming>,
        visitor: Visitor,
        timeouts: &Timeouts,
    ) -> Response<Body> {
        let mut response = match self {
            Self::Sites(router) => router.current().respond(request, visitor, timeouts).await,
            Self::HttpsRedirect(redirect) => redirect.respond(&request),
        };
        if response.extensions().get::<Proxied>().is_some() {
            return response;
        }
        let headers = response.headers_mut();
        // Without this, browsers guess a lifetime from Last-Modified and keep showing old files. It also
        // covers redirects, which would otherwise be remembered after a directory becomes a file.
        headers.entry(CACHE_CONTROL).or_insert(HeaderValue::from_static("no-cache"));
        headers.entry(X_CONTENT_TYPE_OPTIONS).or_insert(HeaderValue::from_static("nosniff"));
        response
    }
}

/// Chooses the site by the requested host name.
pub struct Router {
    hosts: Vec<VirtualHost>,
}

impl Router {
    pub fn open(sites: Vec<SiteConfig>) -> anyhow::Result<Self> {
        ensure_distinct_hosts(&sites)?;
        let password_files: Vec<_> =
            sites.iter().flat_map(|site| &site.auth).map(|rule| rule.users.clone()).collect();
        let router = Self { hosts: sites.into_iter().map(VirtualHost::open).collect::<Result<_, _>>()? };
        password_files.iter().try_for_each(|file| router.ensure_outside(file))?;
        Ok(router)
    }

    pub fn sites(&self) -> impl Iterator<Item = &Site> {
        self.hosts.iter().map(|host| host.site.as_ref())
    }

    pub fn asks_for_passwords(&self) -> bool {
        self.hosts.iter().any(VirtualHost::asks_for_passwords)
    }

    /// Ends responses that would otherwise last as long as the visitor wants.
    pub fn end_streams(&self) {
        self.hosts.iter().for_each(VirtualHost::end_streams);
    }

    /// Refuses a file with a private key that any site would offer for download.
    pub fn ensure_outside(&self, secret: &Path) -> anyhow::Result<()> {
        self.sites().try_for_each(|site| site.ensure_outside(secret))
    }

    async fn respond(
        &self,
        request: Request<Incoming>,
        visitor: Visitor,
        timeouts: &Timeouts,
    ) -> Response<Body> {
        let authority = requested_authority(&request);
        match self.find(authority.as_ref().map(Authority::host)) {
            Some(host) => host.respond(request, visitor, timeouts).await,
            None => plain(StatusCode::MISDIRECTED_REQUEST),
        }
    }

    fn find(&self, name: Option<&str>) -> Option<&VirtualHost> {
        let name = name.map(|name| name.trim_end_matches('.'));
        let claims = |host: &&VirtualHost| {
            host.hosts.iter().any(|claimed| name.is_some_and(|name| claimed.eq_ignore_ascii_case(name)))
        };
        let catch_all = || self.hosts.iter().find(|host| host.hosts.is_empty());
        self.hosts.iter().find(claims).or_else(catch_all)
    }
}

fn ensure_distinct_hosts(sites: &[SiteConfig]) -> anyhow::Result<()> {
    let mut claimed = HashSet::new();
    for host in sites.iter().flat_map(|site| &site.hosts) {
        ensure!(claimed.insert(host.to_ascii_lowercase()), "two sites claim the host {host:?}");
    }
    let catch_alls = sites.iter().filter(|site| site.hosts.is_empty()).count();
    ensure!(catch_alls <= 1, "only one site may leave out its hosts");
    Ok(())
}

/// An absolute request target takes precedence over the `Host` header.
pub fn requested_authority<B>(request: &Request<B>) -> Option<Authority> {
    if let Some(authority) = request.uri().authority() {
        return Some(authority.clone());
    }
    request.headers().get(HOST)?.to_str().ok()?.parse().ok()
}
