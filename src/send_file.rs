use std::{
    fs::File,
    io::{self, SeekFrom},
};

use hyper::{
    HeaderMap, Method, Request, Response, StatusCode,
    header::{
        ACCEPT_RANGES, CONTENT_ENCODING, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, ETAG, HeaderValue,
        LAST_MODIFIED, RANGE, VARY,
    },
};
use tokio::io::AsyncSeekExt;

use crate::{
    body::{self, Body, ExactLength},
    compression::{self, BY_PREFERENCE, Encoding},
    conditional::Validators,
    range::{self, ByteRange, RangeRequest},
    respond::{header_value, plain},
    site::OpenFile,
};

/// Answers with a file, honouring conditions, ranges and compression.
pub async fn send_file<B>(open: OpenFile, request: &Request<B>) -> io::Result<Response<Body>> {
    let is_compressible = compression::is_worthwhile(&open.content_type, open.length);
    let encoding = match open.stored_as {
        None if is_compressible => requested_encoding(request.headers(), &BY_PREFERENCE),
        stored => stored,
    };
    let validators = match encoding {
        Some(encoding) => open.validators.for_encoding(encoding.name()),
        None => open.validators.clone(),
    };
    let content_type = header_value(&open.content_type)?;
    let open_varies = open.has_stored_encodings;

    let mut response = if validators.is_precondition_failed(request.headers()) {
        return Ok(plain(StatusCode::PRECONDITION_FAILED));
    } else if validators.is_not_modified(request.headers()) {
        not_modified()
    } else if let Some(encoding) = open.stored_as {
        let mut response = whole_file(open.file, open.length, request.method());
        response.headers_mut().insert(CONTENT_ENCODING, HeaderValue::from_static(encoding.name()));
        response
    } else if let Some(encoding) = encoding {
        compressed_file(open, encoding, request.method())
    } else {
        whole_or_partial_file(open, request).await?
    };
    let headers = response.headers_mut();
    if is_compressible || open_varies {
        headers.insert(VARY, HeaderValue::from_static("Accept-Encoding"));
    }
    add_validators(headers, &validators)?;
    if response.status().is_success() {
        response.headers_mut().insert(CONTENT_TYPE, content_type);
    }
    Ok(response)
}

/// Answers with a whole file under another status, for the custom error page.
pub fn send_page(open: OpenFile, status: StatusCode, method: &Method) -> io::Result<Response<Body>> {
    let content_type = header_value(&open.content_type)?;
    let mut response = whole_file(open.file, open.length, method);
    *response.status_mut() = status;
    response.headers_mut().insert(CONTENT_TYPE, content_type);
    Ok(response)
}

/// Ranges always address the plain file, because most compressed bytes are produced on the fly
/// and cannot be resumed reliably.
pub fn requested_encoding(headers: &HeaderMap, available: &[Encoding]) -> Option<Encoding> {
    if headers.contains_key(RANGE) { None } else { compression::negotiate(headers, available) }
}

async fn whole_or_partial_file<B>(open: OpenFile, request: &Request<B>) -> io::Result<Response<Body>> {
    match requested_range(&open, request) {
        RangeRequest::Ignored => Ok(whole_file(open.file, open.length, request.method())),
        RangeRequest::Unsatisfiable => unsatisfiable(open.length),
        RangeRequest::Satisfiable(range) => partial_file(open.file, range, open.length).await,
    }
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

fn compressed_file(open: OpenFile, encoding: Encoding, method: &Method) -> Response<Body> {
    let body = if method == Method::HEAD {
        body::empty()
    } else {
        encoding.compress(ExactLength::new(tokio::fs::File::from_std(open.file), open.length))
    };
    let mut response = Response::new(body);
    response.headers_mut().insert(CONTENT_ENCODING, HeaderValue::from_static(encoding.name()));
    response
}

fn whole_file(file: File, length: u64, method: &Method) -> Response<Body> {
    let body = if method == Method::HEAD { body::empty() } else { file_body(file.into(), length) };
    let mut response = Response::new(body);
    response.headers_mut().insert(CONTENT_LENGTH, length.into());
    response
}

async fn partial_file(file: File, range: ByteRange, file_length: u64) -> io::Result<Response<Body>> {
    let mut file = tokio::fs::File::from_std(file);
    file.seek(SeekFrom::Start(range.start)).await?;
    let mut response = Response::new(file_body(file, range.length));
    *response.status_mut() = StatusCode::PARTIAL_CONTENT;
    let content_range = format!("bytes {}-{}/{file_length}", range.start, range.last());
    response.headers_mut().insert(CONTENT_RANGE, header_value(&content_range)?);
    response.headers_mut().insert(CONTENT_LENGTH, range.length.into());
    Ok(response)
}

fn file_body(file: tokio::fs::File, length: u64) -> Body {
    body::stream(ExactLength::new(file, length))
}

fn unsatisfiable(file_length: u64) -> io::Result<Response<Body>> {
    let mut response = plain(StatusCode::RANGE_NOT_SATISFIABLE);
    response.headers_mut().insert(CONTENT_RANGE, header_value(&format!("bytes */{file_length}"))?);
    Ok(response)
}

fn not_modified() -> Response<Body> {
    let mut response = Response::new(body::empty());
    *response.status_mut() = StatusCode::NOT_MODIFIED;
    response
}

fn add_validators(headers: &mut HeaderMap, validators: &Validators) -> io::Result<()> {
    headers.insert(ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    headers.insert(ETAG, header_value(&validators.etag)?);
    if let Some(time) = validators.last_modified {
        headers.insert(LAST_MODIFIED, header_value(&httpdate::fmt_http_date(time))?);
    }
    Ok(())
}
