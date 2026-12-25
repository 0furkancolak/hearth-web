use std::{io, sync::Arc};

use hyper::{
    Method, Request, Response, StatusCode,
    body::Incoming,
    header::{CACHE_CONTROL, CONTENT_TYPE, HeaderValue},
};

use crate::{
    body::{self, Body},
    config::{SiteConfig, Timeouts},
    listing::Listing,
    proxy::{ProxyRule, Visitor},
    request_path::RequestPath,
    respond::{failure, method_not_allowed, plain, redirect},
    rules::{HeaderRule, RedirectRule, RewriteRule},
    send_file::{send_file, send_page},
    site::{Found, OpenFile, Site},
};

/// One site with the rules that apply to it.
pub struct VirtualHost {
    pub hosts: Vec<String>,
    pub site: Arc<Site>,
    redirects: Vec<RedirectRule>,
    rewrites: Vec<RewriteRule>,
    headers: Vec<HeaderRule>,
    proxies: Vec<ProxyRule>,
}

impl VirtualHost {
    pub fn open(config: SiteConfig) -> anyhow::Result<Self> {
        Ok(Self {
            hosts: config.hosts,
            site: Arc::new(Site::open(&config.root, config.files)?),
            redirects: config.redirects,
            rewrites: config.rewrites,
            headers: config.headers,
            proxies: config.proxies,
        })
    }

    pub async fn respond(
        &self,
        request: Request<Incoming>,
        visitor: Visitor,
        timeouts: &Timeouts,
    ) -> Response<Body> {
        let Ok(path) = RequestPath::parse(request.uri().path()) else {
            return plain(StatusCode::BAD_REQUEST);
        };
        let mut response = self.answer(&path, request, visitor, timeouts).await;
        for rule in &self.headers {
            rule.apply(&path, visitor.is_secure, response.headers_mut());
        }
        response
    }

    async fn answer(
        &self,
        path: &RequestPath,
        request: Request<Incoming>,
        visitor: Visitor,
        timeouts: &Timeouts,
    ) -> Response<Body> {
        let query = request.uri().query();
        let redirected = self.redirects.iter().find_map(|rule| Some((rule, rule.location(path, query)?)));
        if let Some((rule, location)) = redirected {
            return redirect(rule.status(), &location);
        }
        if let Some(proxy) = self.proxies.iter().find(|proxy| proxy.matches(path)) {
            return proxy.forward(request, path, visitor, timeouts).await;
        }
        if !matches!(*request.method(), Method::GET | Method::HEAD) {
            return method_not_allowed();
        }
        // Only the first matching rule applies, so rewrites cannot loop.
        let rewritten = self.rewrites.iter().find_map(|rule| rule.apply(path));
        let path = rewritten.unwrap_or_else(|| path.clone());
        self.serve_files(path, &request).await.unwrap_or_else(|error| failure(&error))
    }

    async fn serve_files<B>(&self, path: RequestPath, request: &Request<B>) -> io::Result<Response<Body>> {
        let directory_url = with_query(path.directory_url(), request.uri().query());
        let site = self.site.clone();
        let found =
            tokio::task::spawn_blocking(move || site.find(&path)).await.map_err(io::Error::other)??;
        match found {
            Found::File(file) => {
                let mut response = send_file(file, request).await?;
                if !response.status().is_client_error() {
                    response.headers_mut().insert(CACHE_CONTROL, self.site.cache_control().clone());
                }
                Ok(response)
            }
            Found::Fallback(file) => send_file(file, request).await,
            Found::Listing(listing) => Ok(directory_listing(&listing)),
            Found::DirectoryWithoutSlash => Ok(redirect(StatusCode::MOVED_PERMANENTLY, &directory_url)),
            Found::Missing(page) => missing(page, request.method()),
        }
    }
}

fn missing(page: Option<OpenFile>, method: &Method) -> io::Result<Response<Body>> {
    match page {
        Some(page) => send_page(page, StatusCode::NOT_FOUND, method),
        None => Ok(plain(StatusCode::NOT_FOUND)),
    }
}

fn directory_listing(listing: &Listing) -> Response<Body> {
    let mut response = Response::new(body::text(listing.to_html()));
    response.headers_mut().insert(CONTENT_TYPE, HeaderValue::from_static("text/html; charset=utf-8"));
    response
}

fn with_query(mut url: String, query: Option<&str>) -> String {
    if let Some(query) = query {
        url.push('?');
        url.push_str(query);
    }
    url
}
