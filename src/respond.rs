use std::{
    io::{self, ErrorKind, SeekFrom},
    sync::Arc,
};

use bytes::Bytes;
use futures_util::TryStreamExt;
use http_body_util::{BodyExt, Empty, Full, StreamBody, combinators::UnsyncBoxBody};
use hyper::{
    HeaderMap, Method, Request, Response, StatusCode,
    body::Frame,
    header::{
        ACCEPT_RANGES, ALLOW, CACHE_CONTROL, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, ETAG, HeaderValue,
        LAST_MODIFIED, LOCATION, RANGE, X_CONTENT_TYPE_OPTIONS,
    },
};
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_util::io::ReaderStream;

use crate::{
    conditional::Validators,
    log,
    range::{self, ByteRange, RangeRequest},
    request_path::RequestPath,
    site::{Found, OpenFile, Site},
};

const FILE_CHUNK: usize = 64 * 1024;

pub type Body = UnsyncBoxBody<Bytes, io::Error>;

/// Answers one request. Failures become status codes, so this never returns an error.
pub async fn respond<B>(site: Arc<Site>, request: &Request<B>) -> Response<Body> {
    let mut response = match *request.method() {
        Method::GET | Method::HEAD => answer(site, request).await.unwrap_or_else(|error| failure(&error)),
        _ => method_not_allowed(),
    };
    // Without this, browsers guess a lifetime from Last-Modified and keep showing old files. It also
    // covers redirects, which would otherwise be remembered after a directory becomes a file.
    response.headers_mut().insert(CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    response.headers_mut().insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    response
}

async fn answer<B>(site: Arc<Site>, request: &Request<B>) -> io::Result<Response<Body>> {
    let Ok(path) = RequestPath::parse(request.uri().path()) else {
        return Ok(plain(StatusCode::BAD_REQUEST));
    };
    let directory_url = path.directory_url();
    let found = tokio::task::spawn_blocking(move || site.find(&path)).await.map_err(io::Error::other)??;
    match found {
        Found::File(file) => send_file(file, request).await,
        Found::DirectoryWithoutSlash => redirect(directory_url, request.uri().query()),
    }
}

async fn send_file<B>(open: OpenFile, request: &Request<B>) -> io::Result<Response<Body>> {
    let mut response = if open.validators.is_not_modified(request.headers()) {
        empty(StatusCode::NOT_MODIFIED)
    } else {
        match requested_range(&open, request) {
            RangeRequest::Ignored => whole_file(open.file, open.length, request.method()),
            RangeRequest::Unsatisfiable => unsatisfiable(open.length)?,
            RangeRequest::Satisfiable(range) => partial_file(open.file, range, open.length).await?,
        }
    };
    let is_file_content = response.status().is_success();
    if is_file_content {
        response.headers_mut().insert(CONTENT_TYPE, header_value(&open.content_type)?);
    }
    add_validators(response.headers_mut(), &open.validators)?;
    Ok(response)
}

fn requested_range<B>(open: &OpenFile, request: &Request<B>) -> RangeRequest {
    let header = request.headers().get(RANGE).and_then(|value| value.to_str().ok());
    match header {
        Some(header)
            if request.method() == Method::GET && open.validators.allows_range(request.headers()) =>
        {
            range::parse(header, open.length)
        }
        _ => RangeRequest::Ignored,
    }
}

fn whole_file(file: std::fs::File, length: u64, method: &Method) -> Response<Body> {
    let body = if method == Method::HEAD { empty_body() } else { file_body(file.into(), length) };
    let mut response = Response::new(body);
    response.headers_mut().insert(CONTENT_LENGTH, length.into());
    response
}

async fn partial_file(file: std::fs::File, range: ByteRange, file_length: u64) -> io::Result<Response<Body>> {
    let mut file = tokio::fs::File::from_std(file);
    file.seek(SeekFrom::Start(range.start)).await?;
    let mut response = Response::new(file_body(file, range.length));
    *response.status_mut() = StatusCode::PARTIAL_CONTENT;
    let content_range = format!("bytes {}-{}/{file_length}", range.start, range.last());
    response.headers_mut().insert(CONTENT_RANGE, header_value(&content_range)?);
    response.headers_mut().insert(CONTENT_LENGTH, range.length.into());
    Ok(response)
}

/// Streams at most `length` bytes. If the file shrinks meanwhile, hyper sees fewer bytes
/// than `Content-Length` and closes the connection, so the client notices the truncation.
fn file_body(file: tokio::fs::File, length: u64) -> Body {
    let chunks = ReaderStream::with_capacity(file.take(length), FILE_CHUNK);
    StreamBody::new(chunks.map_ok(Frame::data)).boxed_unsync()
}

fn add_validators(headers: &mut HeaderMap, validators: &Validators) -> io::Result<()> {
    headers.insert(ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    headers.insert(ETAG, header_value(&validators.etag)?);
    if let Some(time) = validators.last_modified {
        headers.insert(LAST_MODIFIED, header_value(&httpdate::fmt_http_date(time))?);
    }
    Ok(())
}

fn unsatisfiable(file_length: u64) -> io::Result<Response<Body>> {
    let mut response = plain(StatusCode::RANGE_NOT_SATISFIABLE);
    response.headers_mut().insert(CONTENT_RANGE, header_value(&format!("bytes */{file_length}"))?);
    Ok(response)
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

fn method_not_allowed() -> Response<Body> {
    let mut response = plain(StatusCode::METHOD_NOT_ALLOWED);
    response.headers_mut().insert(ALLOW, HeaderValue::from_static("GET, HEAD"));
    response
}

fn failure(error: &io::Error) -> Response<Body> {
    let status = status_for(error.kind());
    if status.is_server_error() {
        log::error(format_args!("request failed: {error}"));
    }
    plain(status)
}

fn status_for(kind: ErrorKind) -> StatusCode {
    match kind {
        ErrorKind::NotFound | ErrorKind::NotADirectory | ErrorKind::InvalidFilename => StatusCode::NOT_FOUND,
        // Also what cap-std reports for a path or symlink that leaves the root.
        ErrorKind::PermissionDenied => StatusCode::FORBIDDEN,
        _ => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

/// A short text response that repeats the status, such as `404 Not Found`.
fn plain(status: StatusCode) -> Response<Body> {
    let text = Bytes::from(format!("{status}\n"));
    let mut response = Response::new(Full::new(text).map_err(|never| match never {}).boxed_unsync());
    *response.status_mut() = status;
    response.headers_mut().insert(CONTENT_TYPE, HeaderValue::from_static("text/plain; charset=utf-8"));
    response
}

fn empty(status: StatusCode) -> Response<Body> {
    let mut response = Response::new(empty_body());
    *response.status_mut() = status;
    response
}

fn empty_body() -> Body {
    Empty::new().map_err(|never| match never {}).boxed_unsync()
}

fn header_value(text: &str) -> io::Result<HeaderValue> {
    HeaderValue::from_bytes(text.as_bytes()).map_err(io::Error::other)
}
