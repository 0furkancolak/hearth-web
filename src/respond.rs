//! Small responses shared by everything that answers requests.

use std::io::{self, ErrorKind};

use hyper::{
    Response, StatusCode,
    header::{ALLOW, CONTENT_TYPE, HeaderValue, LOCATION},
};

use crate::{
    body::{self, Body},
    log,
};

pub fn redirect(status: StatusCode, location: &str) -> Response<Body> {
    let Ok(location) = header_value(location) else {
        return plain(StatusCode::BAD_REQUEST);
    };
    let mut response = plain(status);
    response.headers_mut().insert(LOCATION, location);
    response
}

pub fn method_not_allowed() -> Response<Body> {
    let mut response = plain(StatusCode::METHOD_NOT_ALLOWED);
    response.headers_mut().insert(ALLOW, HeaderValue::from_static("GET, HEAD"));
    response
}

pub fn failure(error: &io::Error) -> Response<Body> {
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
