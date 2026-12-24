use std::{
    io::{self, ErrorKind},
    sync::Arc,
};

use hyper::{
    Method, Request, Response, StatusCode,
    header::{ALLOW, CACHE_CONTROL, CONTENT_TYPE, HeaderValue, LOCATION, X_CONTENT_TYPE_OPTIONS},
};

use crate::{
    body::{self, Body},
    listing::Listing,
    log,
    redirect::HttpsRedirect,
    request_path::RequestPath,
    send_file::{send_file, send_page},
    site::{Found, OpenFile, Site},
};

/// What a listening address offers.
#[derive(Clone)]
pub enum Service {
    Files(Arc<Site>),
    HttpsRedirect(Arc<HttpsRedirect>),
}

impl Service {
    /// Answers one request. Failures become status codes, so this never returns an error.
    pub async fn respond<B>(&self, request: &Request<B>) -> Response<Body> {
        let mut response = match self {
            Self::Files(site) => serve_site(site, request).await,
            Self::HttpsRedirect(redirect) => redirect.respond(request),
        };
        let headers = response.headers_mut();
        // Without this, browsers guess a lifetime from Last-Modified and keep showing old files. It also
        // covers redirects, which would otherwise be remembered after a directory becomes a file.
        headers.entry(CACHE_CONTROL).or_insert(HeaderValue::from_static("no-cache"));
        headers.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
        response
    }
}

async fn serve_site<B>(site: &Arc<Site>, request: &Request<B>) -> Response<Body> {
    match *request.method() {
        Method::GET | Method::HEAD => answer(site, request).await.unwrap_or_else(|error| failure(&error)),
        _ => method_not_allowed(),
    }
}

async fn answer<B>(site: &Arc<Site>, request: &Request<B>) -> io::Result<Response<Body>> {
    let Ok(path) = RequestPath::parse(request.uri().path()) else {
        return Ok(plain(StatusCode::BAD_REQUEST));
    };
    let directory_url = path.directory_url();
    let searched = site.clone();
    let found =
        tokio::task::spawn_blocking(move || searched.find(&path)).await.map_err(io::Error::other)??;
    match found {
        Found::File(file) => {
            let mut response = send_file(file, request).await?;
            if !response.status().is_client_error() {
                response.headers_mut().insert(CACHE_CONTROL, site.cache_control().clone());
            }
            Ok(response)
        }
        Found::Fallback(file) => send_file(file, request).await,
        Found::Listing(listing) => Ok(directory_listing(&listing)),
        Found::DirectoryWithoutSlash => redirect(directory_url, request.uri().query()),
        Found::Missing(page) => missing(page, request.method()),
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

fn redirect(mut location: String, query: Option<&str>) -> io::Result<Response<Body>> {
    if let Some(query) = query {
        location.push('?');
        location.push_str(query);
    }
    let mut response = plain(StatusCode::MOVED_PERMANENTLY);
    response.headers_mut().insert(LOCATION, header_value(&location)?);
    Ok(response)
}

pub fn method_not_allowed() -> Response<Body> {
    let mut response = plain(StatusCode::METHOD_NOT_ALLOWED);
    response.headers_mut().insert(ALLOW, HeaderValue::from_static("GET, HEAD"));
    response
}

fn failure(error: &io::Error) -> Response<Body> {
    // Also what cap-std reports for a path or symlink that leaves the root.
    if error.kind() == ErrorKind::PermissionDenied {
        return plain(StatusCode::FORBIDDEN);
    }
    log::error(format_args!("request failed: {error}"));
    plain(StatusCode::INTERNAL_SERVER_ERROR)
}

/// A short text response that repeats the status, such as `404 Not Found`.
pub fn plain(status: StatusCode) -> Response<Body> {
    let mut response = Response::new(body::text(format!("{status}\n")));
    *response.status_mut() = status;
    response.headers_mut().insert(CONTENT_TYPE, HeaderValue::from_static("text/plain; charset=utf-8"));
    response
}

pub fn header_value(text: &str) -> io::Result<HeaderValue> {
    HeaderValue::from_bytes(text.as_bytes()).map_err(io::Error::other)
}
