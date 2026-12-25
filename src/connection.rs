use std::{
    convert::Infallible,
    net::SocketAddr,
    pin::Pin,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use http_body_util::BodyExt;
use hyper::{
    Request, Response,
    body::Incoming,
    server::conn::{http1, http2},
    service::service_fn,
};
use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use rustls_acme::acme::ACME_TLS_ALPN_NAME;
use tokio::{
    io::{AsyncRead, AsyncWrite},
    net::TcpStream,
    sync::Semaphore,
    time::{sleep, timeout},
};
use tokio_io_timeout::TimeoutStream;
use tokio_rustls::{TlsAcceptor, server::TlsStream};
use tokio_util::sync::CancellationToken;

use crate::{
    activity::{Activity, TrackedBody, Verdict},
    body::Body,
    config::Timeouts,
    log,
    proxy::{Tunnel, Visitor},
    router::Service,
    tls::HTTP2_ALPN,
};

/// Bounds the size of a request head; hyper refuses larger ones.
const MAX_REQUEST_HEAD: u16 = 16 * 1024;
/// Enough for a browser to load a page in parallel.
const MAX_HTTP2_STREAMS: u32 = 32;
/// How long an idle HTTP/2 client may take to acknowledge that the connection ends.
const HTTP2_GOODBYE: Duration = Duration::from_secs(1);

type Tcp = Pin<Box<TimeoutStream<TcpStream>>>;

/// Serves accepted connections, each with its own copy.
#[derive(Clone)]
pub struct ConnectionHandler {
    pub service: Service,
    pub tls: Option<TlsAcceptor>,
    pub timeouts: Arc<Timeouts>,
    /// One permit per response in progress, as many as connections. HTTP/2 streams could
    /// otherwise open far more files than the process may have.
    pub responses: Arc<Semaphore>,
}

impl ConnectionHandler {
    pub async fn handle(self, tcp: TcpStream, peer: SocketAddr, shutdown: CancellationToken) {
        let tcp = self.with_write_timeout(tcp);
        let Some(acceptor) = self.tls.clone() else {
            return self.serve_http1(tcp, peer, &shutdown).await;
        };
        // A client that never finishes its handshake must not delay the shutdown.
        let handshake = shutdown.run_until_cancelled(self.accept_tls(acceptor, tcp)).await;
        let Some(Some(stream)) = handshake else {
            return;
        };
        match stream.get_ref().1.alpn_protocol() {
            // The ACME server only wanted to see the challenge certificate.
            Some(ACME_TLS_ALPN_NAME) => {}
            Some(HTTP2_ALPN) => self.serve_http2(stream, peer, &shutdown).await,
            _ => self.serve_http1(stream, peer, &shutdown).await,
        }
    }

    fn with_write_timeout(&self, tcp: TcpStream) -> Tcp {
        let mut stream = TimeoutStream::new(tcp);
        stream.set_write_timeout(Some(self.timeouts.write_stall));
        Box::pin(stream)
    }

    async fn accept_tls(&self, acceptor: TlsAcceptor, tcp: Tcp) -> Option<TlsStream<Tcp>> {
        timeout(self.timeouts.tls_handshake, acceptor.accept(tcp)).await.ok()?.ok()
    }

    async fn serve_http1(
        &self,
        stream: impl AsyncRead + AsyncWrite + Send + Unpin + 'static,
        peer: SocketAddr,
        shutdown: &CancellationToken,
    ) {
        let activity = Activity::new();
        let tunnel = Mutex::new(None);
        let service = service_fn(async |request| {
            let mut response = self.answer(request, peer, &activity).await?;
            let requested = response.extensions_mut().remove::<Tunnel>();
            *tunnel.lock().unwrap_or_else(PoisonError::into_inner) = requested;
            Ok::<_, Infallible>(response)
        });
        let connection = http1::Builder::new()
            .timer(TokioTimer::new())
            .header_read_timeout(self.timeouts.request_head)
            .max_buf_size(MAX_REQUEST_HEAD.into())
            .serve_connection(TokioIo::new(stream), service)
            .with_upgrades();
        tokio::pin!(connection);
        // Errors here mean the client left, stalled or sent an invalid request, which is routine.
        let finished = shutdown.run_until_cancelled(connection.as_mut()).await;
        if finished.is_none() {
            connection.as_mut().graceful_shutdown();
            let _ = connection.await;
        }
        // Running the tunnel here keeps it within the connection limit and ends it on shutdown.
        let tunnel = tunnel.lock().unwrap_or_else(PoisonError::into_inner).take();
        if let Some(tunnel) = tunnel {
            shutdown.run_until_cancelled(tunnel.run()).await;
        }
    }

    async fn serve_http2(
        self,
        stream: impl AsyncRead + AsyncWrite + Send + Unpin + 'static,
        peer: SocketAddr,
        shutdown: &CancellationToken,
    ) {
        let activity = Activity::new();
        let handler = Arc::new(self);
        let service = service_fn(|request| {
            let (handler, activity) = (handler.clone(), activity.clone());
            async move { handler.answer(request, peer, &activity).await }
        });
        let connection = http2::Builder::new(TokioExecutor::new())
            .timer(TokioTimer::new())
            .max_concurrent_streams(MAX_HTTP2_STREAMS)
            .max_header_list_size(MAX_REQUEST_HEAD.into())
            .serve_connection(TokioIo::new(stream), service);
        tokio::pin!(connection);
        let verdict = tokio::select! {
            _ = connection.as_mut() => return,
            verdict = handler.watch(&activity) => verdict,
            () = shutdown.cancelled() => Verdict::Healthy,
        };
        connection.as_mut().graceful_shutdown();
        match verdict {
            // Shutting down: active responses may finish within the grace period.
            Verdict::Healthy => drop(connection.await),
            Verdict::Idle => drop(timeout(HTTP2_GOODBYE, connection).await),
            Verdict::Stalled => {}
        }
    }

    /// Waits until the client has been idle or stalled for too long.
    async fn watch(&self, activity: &Activity) -> Verdict {
        let (idle_limit, stall_limit) = (self.timeouts.request_head, self.timeouts.write_stall);
        loop {
            sleep(idle_limit.min(stall_limit) / 4).await;
            match activity.verdict(idle_limit, stall_limit) {
                Verdict::Healthy => {}
                verdict => return verdict,
            }
        }
    }

    async fn answer(
        &self,
        request: Request<Incoming>,
        peer: SocketAddr,
        activity: &Arc<Activity>,
    ) -> Result<Response<Body>, Infallible> {
        let active = activity.begin();
        // The semaphore is never closed, so there is always a permit in the end.
        let slot = self.responses.clone().acquire_owned().await.ok();
        // The query is left out because it may carry tokens.
        let (method, path) = (request.method().clone(), request.uri().path().to_owned());
        let visitor = Visitor { address: peer.ip().to_canonical(), is_secure: self.tls.is_some() };
        let response = self.service.respond(request, visitor, &self.timeouts).await;
        log::info(format_args!("{} {method} {path} {}", visitor.address, response.status().as_u16()));
        Ok(response.map(|body| TrackedBody::new(body, active, slot).boxed_unsync()))
    }
}
