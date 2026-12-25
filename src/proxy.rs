//! Forwards requests below a path to another HTTP service, including WebSocket connections.

mod upload;

use std::{
    net::IpAddr,
    pin::Pin,
    sync::{Arc, Mutex, PoisonError},
    task::{Context, Poll},
};

use anyhow::{Context as _, Error, ensure};
use bytes::Bytes;
use futures_util::future::{BoxFuture, FutureExt};
use http_body_util::BodyExt;
use hyper::{
    HeaderMap, Request, Response, StatusCode, Uri, Version,
    body::{Body as HttpBody, Frame, Incoming, SizeHint},
    client::conn::http1,
    header::{
        CONNECTION, COOKIE, EXPECT, HOST, HeaderName, HeaderValue, TE, TRAILER, TRANSFER_ENCODING, UPGRADE,
    },
    http::uri::Authority,
    upgrade::OnUpgrade,
};
use hyper_util::rt::TokioIo;
use serde::Deserialize;
use tokio::{io::copy_bidirectional, net::TcpStream, time::timeout};
use tokio_util::task::AbortOnDropHandle;

use crate::{
    body::Body,
    config::Timeouts,
    log,
    request_path::{RequestPath, escape_segment_leniently},
    respond::plain,
    router::requested_authority,
    rules::Pattern,
};
use upload::Upload;

const DEFAULT_HTTP_PORT: u16 = 80;
/// Headers that concern a single connection and must not be passed on.
const HOP_BY_HOP: [HeaderName; 5] = [CONNECTION, TE, TRAILER, TRANSFER_ENCODING, UPGRADE];
const NON_STANDARD_HOP_BY_HOP: [&str; 3] = ["keep-alive", "proxy-connection", "proxy-authenticate"];
/// Set by this server, so a visitor's own values are dropped rather than trusted.
const FORWARDED_FOR: HeaderName = HeaderName::from_static("x-forwarded-for");
const FORWARDED_HOST: HeaderName = HeaderName::from_static("x-forwarded-host");
const FORWARDED_PROTO: HeaderName = HeaderName::from_static("x-forwarded-proto");
const SPOOFABLE: [&str; 2] = ["forwarded", "x-real-ip"];

#[derive(Clone, Debug, Deserialize)]
#[serde(try_from = "RawProxy")]
pub struct ProxyRule {
    path: Pattern,
    upstream: Authority,
    strips_prefix: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawProxy {
    path: Pattern,
    to: String,
    #[serde(default)]
    strip_prefix: bool,
}

impl TryFrom<RawProxy> for ProxyRule {
    type Error = Error;

    fn try_from(raw: RawProxy) -> Result<Self, Error> {
        let to: Uri = raw.to.parse().with_context(|| format!("invalid proxy target {:?}", raw.to))?;
        let is_plain_origin = to.scheme_str() == Some("http") && to.path() == "/" && to.query().is_none();
        ensure!(is_plain_origin, "proxy target {:?} must look like \"http://127.0.0.1:3000\"", raw.to);
        let upstream = to.authority().context("proxy target has no host")?.clone();
        ensure!(!upstream.as_str().contains('@'), "proxy target must not contain a user name");
        Ok(Self { path: raw.path.with_everything_below(), upstream, strips_prefix: raw.strip_prefix })
    }
}

/// The connection a request came from.
#[derive(Clone, Copy)]
pub struct Visitor {
    pub address: IpAddr,
    pub is_secure: bool,
}

/// Marks responses whose headers belong to the other service.
#[derive(Clone)]
pub struct Proxied;

/// Carries raw bytes after a protocol switch. It has to be run by the connection that asked for it.
#[derive(Clone)]
pub struct Tunnel {
    future: Arc<Mutex<Option<BoxFuture<'static, ()>>>>,
}

impl Tunnel {
    fn new(future: BoxFuture<'static, ()>) -> Self {
        Self { future: Arc::new(Mutex::new(Some(future))) }
    }

    pub async fn run(self) {
        let future = self.future.lock().unwrap_or_else(PoisonError::into_inner).take();
        if let Some(future) = future {
            future.await;
        }
    }
}

impl ProxyRule {
    pub fn matches(&self, path: &RequestPath) -> bool {
        self.path.matches(path)
    }

    pub async fn forward(
        &self,
        request: Request<Incoming>,
        path: &RequestPath,
        visitor: Visitor,
        timeouts: &Timeouts,
    ) -> Response<Body> {
        let mut response = self.exchange(request, path, visitor, timeouts).await.unwrap_or_else(|failure| {
            log::error(format_args!("proxy to {}: {:#}", self.upstream, failure.reason));
            plain(failure.status)
        });
        response.extensions_mut().insert(Proxied);
        response
    }

    async fn exchange(
        &self,
        mut request: Request<Incoming>,
        path: &RequestPath,
        visitor: Visitor,
        timeouts: &Timeouts,
    ) -> Result<Response<Body>, Failure> {
        let requested_protocol = requested_upgrade(&request);
        let client_side = requested_protocol.is_some().then(|| hyper::upgrade::on(&mut request));
        let target = self.target(path, request.uri().query())?;
        let (parts, body) = request.into_parts();
        let (upload, upload_finished) = Upload::new(body, timeouts.write_stall);
        let mut forwarded = Request::new(upload);
        *forwarded.method_mut() = parts.method.clone();
        *forwarded.uri_mut() = target;
        *forwarded.headers_mut() = forwarded_headers(parts, visitor, requested_protocol);

        let mut upstream = self.connect(timeouts).await?;
        let limit = async {
            upload_finished.await;
            tokio::time::sleep(timeouts.upstream_response).await;
        };
        let mut response = tokio::select! {
            response = upstream.sender.send_request(forwarded) => response.context("no valid response")?,
            () = limit => return Err(Failure::timeout("no response in time")),
        };
        if response.status() == StatusCode::SWITCHING_PROTOCOLS {
            return switch_protocols(client_side, response, upstream.connection);
        }
        remove_hop_by_hop(response.headers_mut());
        let connection = upstream.connection;
        Ok(response.map(|body| {
            UpstreamBody { body, _connection: connection }.map_err(std::io::Error::other).boxed_unsync()
        }))
    }

    fn target(&self, path: &RequestPath, query: Option<&str>) -> Result<Uri, Failure> {
        let stripped = self.path.rest_of(path).filter(|_| self.strips_prefix);
        let names: Vec<_> =
            stripped.unwrap_or(path.segments()).iter().map(|name| escape_segment_leniently(name)).collect();
        let slash = if path.has_trailing_slash() && !names.is_empty() { "/" } else { "" };
        let query = query.map(|query| format!("?{query}")).unwrap_or_default();
        Ok(format!("/{}{slash}{query}", names.join("/")).parse::<Uri>().context("cannot build the target")?)
    }

    async fn connect(&self, timeouts: &Timeouts) -> Result<UpstreamConnection, Failure> {
        let host = self.upstream.host().trim_start_matches('[').trim_end_matches(']');
        let port = self.upstream.port_u16().unwrap_or(DEFAULT_HTTP_PORT);
        let tcp = timeout(timeouts.upstream_connect, TcpStream::connect((host, port)))
            .await
            .map_err(|_| Failure::timeout("cannot connect in time"))?
            .context("cannot connect")?;
        let (sender, connection) = http1::handshake(TokioIo::new(tcp)).await.context("cannot connect")?;
        let connection = tokio::spawn(async move {
            // Problems surface through the request that uses the connection.
            let _ = connection.with_upgrades().await;
        });
        Ok(UpstreamConnection { sender, connection: AbortOnDropHandle::new(connection) })
    }
}

struct UpstreamConnection {
    sender: http1::SendRequest<Upload>,
    connection: AbortOnDropHandle<()>,
}

/// Closes the upstream connection as soon as the visitor is gone.
struct UpstreamBody {
    body: Incoming,
    _connection: AbortOnDropHandle<()>,
}

impl HttpBody for UpstreamBody {
    type Data = Bytes;
    type Error = hyper::Error;

    fn poll_frame(mut self: Pin<&mut Self>, cx: &mut Context) -> Poll<Option<hyper::Result<Frame<Bytes>>>> {
        Pin::new(&mut self.body).poll_frame(cx)
    }

    fn is_end_stream(&self) -> bool {
        self.body.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.body.size_hint()
    }
}

struct Failure {
    status: StatusCode,
    reason: Error,
}

impl Failure {
    fn timeout(reason: &'static str) -> Self {
        Self { status: StatusCode::GATEWAY_TIMEOUT, reason: Error::msg(reason) }
    }
}

impl From<Error> for Failure {
    fn from(reason: Error) -> Self {
        Self { status: StatusCode::BAD_GATEWAY, reason }
    }
}

fn requested_upgrade<B>(request: &Request<B>) -> Option<HeaderValue> {
    let is_announced = request.version() == Version::HTTP_11
        && connection_options(request.headers()).any(|option| option.eq_ignore_ascii_case("upgrade"));
    request.headers().get(UPGRADE).filter(|_| is_announced).cloned()
}

fn connection_options(headers: &HeaderMap) -> impl Iterator<Item = &str> {
    let values = headers.get_all(CONNECTION).iter().filter_map(|value| value.to_str().ok());
    values.flat_map(|value| value.split(',')).map(str::trim)
}

fn remove_hop_by_hop(headers: &mut HeaderMap) {
    let listed: Vec<String> = connection_options(headers).map(str::to_owned).collect();
    let names = listed.iter().map(String::as_str).chain(NON_STANDARD_HOP_BY_HOP);
    names.for_each(|name| drop(headers.remove(name)));
    HOP_BY_HOP.iter().for_each(|name| drop(headers.remove(name)));
}

fn forwarded_headers(
    parts: hyper::http::request::Parts,
    visitor: Visitor,
    upgrade: Option<HeaderValue>,
) -> HeaderMap {
    let host = requested_authority(&Request::from_parts(parts.clone(), ()));
    let mut headers = parts.headers;
    remove_hop_by_hop(&mut headers);
    SPOOFABLE.iter().for_each(|name| drop(headers.remove(*name)));
    // This server already answers it, as soon as the body is read.
    headers.remove(EXPECT);
    join_cookies(&mut headers);

    let protocol = if visitor.is_secure { "https" } else { "http" };
    headers.insert(FORWARDED_PROTO, HeaderValue::from_static(protocol));
    set_or_remove(&mut headers, FORWARDED_FOR, Some(visitor.address.to_string()));
    let host = host.map(|host| host.as_str().to_owned());
    set_or_remove(&mut headers, FORWARDED_HOST, host.clone());
    set_or_remove(&mut headers, HOST, host);
    if let Some(protocol) = upgrade {
        headers.insert(CONNECTION, HeaderValue::from_static("upgrade"));
        headers.insert(UPGRADE, protocol);
    }
    headers
}

fn set_or_remove(headers: &mut HeaderMap, name: HeaderName, value: Option<String>) {
    match value.and_then(|value| HeaderValue::try_from(value).ok()) {
        Some(value) => drop(headers.insert(name, value)),
        None => drop(headers.remove(name)),
    }
}

/// HTTP/2 may split cookies into several fields, which HTTP/1.1 does not allow.
fn join_cookies(headers: &mut HeaderMap) {
    let cookies: Vec<&[u8]> = headers.get_all(COOKIE).iter().map(HeaderValue::as_bytes).collect();
    if cookies.len() > 1
        && let Ok(joined) = HeaderValue::from_bytes(&cookies.join(&b"; "[..]))
    {
        headers.insert(COOKIE, joined);
    }
}

/// Answers the visitor's upgrade and prepares the tunnel between both sides.
fn switch_protocols(
    client_side: Option<OnUpgrade>,
    mut response: Response<Incoming>,
    connection: AbortOnDropHandle<()>,
) -> Result<Response<Body>, Failure> {
    let client_side = client_side.context("the service switched protocols without being asked")?;
    let protocol = response.headers().get(UPGRADE).cloned().context("the service named no protocol")?;
    let upstream_side = hyper::upgrade::on(&mut response);
    let tunnel = async move {
        let _connection = connection;
        if let Ok((client, upstream)) = tokio::try_join!(client_side, upstream_side) {
            // Ends when either side closes or fails, which is all there is to know.
            let _ = copy_bidirectional(&mut TokioIo::new(client), &mut TokioIo::new(upstream)).await;
        }
    };
    let mut headers = std::mem::take(response.headers_mut());
    remove_hop_by_hop(&mut headers);
    headers.insert(CONNECTION, HeaderValue::from_static("upgrade"));
    headers.insert(UPGRADE, protocol);
    let mut answer = Response::new(crate::body::empty());
    *answer.status_mut() = StatusCode::SWITCHING_PROTOCOLS;
    *answer.headers_mut() = headers;
    answer.extensions_mut().insert(Tunnel::new(tunnel.boxed()));
    Ok(answer)
}

#[cfg(test)]
mod tests;
