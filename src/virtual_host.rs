use std::{io, sync::Arc};

use hyper::{
    HeaderMap, Method, Request, Response, StatusCode,
    body::Incoming,
    header::{AUTHORIZATION, CACHE_CONTROL, CONTENT_TYPE, HeaderValue},
};

use crate::{
    auth::{Guard, ProtectedPath},
    body::{self, Body},
    config::{Development, SiteConfig, Timeouts},
    listing::Listing,
    live_reload::{self, LiveReload},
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
    live_reload: Option<LiveReload>,
    guard: Arc<Guard>,
}

impl VirtualHost {
    pub fn open(mut config: SiteConfig) -> anyhow::Result<Self> {
        let reloads = config.development == Development::LiveReload;
        if reloads {
            // A reloaded page must not take changed files from the cache of the browser.
            config.files.cache_control = HeaderValue::from_static("no-cache");
        }
        let site = Arc::new(Site::open(&config.root, config.files)?);
        Ok(Self {
            hosts: config.hosts,
            live_reload: reloads.then(|| LiveReload::new(site.clone())),
            guard: Arc::new(Guard::load(&config.auth)?),
            site,
            redirects: config.redirects,
            rewrites: config.rewrites,
            headers: config.headers,
            proxies: config.proxies,
        })
    }

    pub fn asks_for_passwords(&self) -> bool {
        !self.guard.is_empty()
    }

    pub fn end_streams(&self) {
        self.live_reload.iter().for_each(LiveReload::stop);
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
        mut request: Request<Incoming>,
        visitor: Visitor,
        timeouts: &Timeouts,
    ) -> Response<Body> {
        let rule = self.guard.rule_for_path(path);
        if let Some(rule) = &rule
            && let Err(refusal) = rule.admit(request.headers()).await
        {
            return refusal;
        }
        if let Some(live_reload) = &self.live_reload
            && let Some(response) = live_reload.respond(path, request.method()).await
        {
            return response;
        }
        let query = request.uri().query();
        let redirected = self.redirects.iter().find_map(|rule| Some((rule, rule.location(path, query)?)));
        if let Some((rule, location)) = redirected {
            return redirect(rule.status(), &location);
        }
        if let Some(proxy) = self.proxies.iter().find(|proxy| proxy.matches(path)) {
            if rule.is_some() {
                // The password is meant for this server, not for the service behind it.
                request.headers_mut().remove(AUTHORIZATION);
            }
            return proxy.forward(request, path, visitor, timeouts).await;
        }
        if !matches!(*request.method(), Method::GET | Method::HEAD) {
            return method_not_allowed();
        }
        // Only the first matching rule applies, so rewrites cannot loop.
        let rewritten = self.rewrites.iter().find_map(|rule| rule.apply(path));
        let path = rewritten.unwrap_or_else(|| path.clone());
        if let Some(rule) = self.guard.rule_for_path(&path)
            && let Err(refusal) = rule.admit(request.headers()).await
        {
            return refusal;
        }
        self.serve_files(path, &request).await.unwrap_or_else(|error| failure(&error))
    }

    async fn serve_files<B>(&self, path: RequestPath, request: &Request<B>) -> io::Result<Response<Body>> {
        let directory_url = with_query(path.directory_url(), request.uri().query());
        let (found, rule) = self.find(path, request.headers().clone()).await?;
        if let Some(rule) = rule
            && let Err(refusal) = rule.admit(request.headers()).await
        {
            return Ok(refusal);
        }
        match found {
            Found::File(file) | Found::Fallback(file) if self.needs_script(&file) => {
                live_reload::send_page(file, StatusCode::OK, request.method()).await
            }
            Found::File(file) => {
                let mut response = send_file(file, request).await?;
                if !response.status().is_client_error() {
                    response.headers_mut().insert(CACHE_CONTROL, self.site.cache_control().clone());
                }
                Ok(response)
            }
            Found::Fallback(file) => send_file(file, request).await,
            Found::Listing { listing, .. } => Ok(self.directory_listing(&listing)),
            Found::DirectoryWithoutSlash => Ok(redirect(StatusCode::MOVED_PERMANENTLY, &directory_url)),
            Found::Missing(Some(page)) if self.needs_script(&page) => {
                live_reload::send_page(page, StatusCode::NOT_FOUND, request.method()).await
            }
            Found::Missing(page) => missing(page, request.method()),
        }
    }

    /// Looks for the content and the password rule that applies to where it really is.
    async fn find(
        &self,
        path: RequestPath,
        headers: HeaderMap,
    ) -> io::Result<(Found, Option<Arc<ProtectedPath>>)> {
        let (site, guard) = (self.site.clone(), self.guard.clone());
        let adds_scripts = self.live_reload.is_some();
        let look_up = move || {
            let found = match site.find(&path)? {
                Found::File(file) if !(adds_scripts && live_reload::is_page(&file)) => {
                    Found::File(site.prefer_precompressed(file, &headers))
                }
                Found::Fallback(file) if !(adds_scripts && live_reload::is_page(&file)) => {
                    Found::Fallback(site.prefer_precompressed(file, &headers))
                }
                other => other,
            };
            let rule = match found.location() {
                Some(location) => guard.rule_for_file(&site, location)?,
                None => None,
            };
            Ok((found, rule))
        };
        tokio::task::spawn_blocking(look_up).await.map_err(io::Error::other)?
    }

    fn needs_script(&self, file: &OpenFile) -> bool {
        self.live_reload.is_some() && live_reload::is_page(file)
    }

    fn directory_listing(&self, listing: &Listing) -> Response<Body> {
        let mut html = listing.to_html();
        if self.live_reload.is_some() {
            live_reload::add_script(&mut html);
        }
        let mut response = Response::new(body::text(html));
        response.headers_mut().insert(CONTENT_TYPE, HeaderValue::from_static("text/html; charset=utf-8"));
        response
    }
}

fn missing(page: Option<OpenFile>, method: &Method) -> io::Result<Response<Body>> {
    match page {
        Some(page) => send_page(page, StatusCode::NOT_FOUND, method),
        None => Ok(plain(StatusCode::NOT_FOUND)),
    }
}

fn with_query(mut url: String, query: Option<&str>) -> String {
    if let Some(query) = query {
        url.push('?');
        url.push_str(query);
    }
    url
}
