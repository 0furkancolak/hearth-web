use std::{convert::Infallible, net::SocketAddr, pin::Pin, sync::Arc};

use hyper::{Request, Response, body::Incoming, server::conn::http1, service::service_fn};
use hyper_util::rt::{TokioIo, TokioTimer};
use rustls_acme::acme::ACME_TLS_ALPN_NAME;
use tokio::{
    io::{AsyncRead, AsyncWrite},
    net::TcpStream,
    time::timeout,
};
use tokio_io_timeout::TimeoutStream;
use tokio_rustls::{TlsAcceptor, server::TlsStream};
use tokio_util::sync::CancellationToken;

use crate::{body::Body, config::Timeouts, log, router::Service};

/// Bounds the size of a request head; hyper answers 431 beyond it.
const MAX_REQUEST_HEAD: usize = 16 * 1024;

type Tcp = Pin<Box<TimeoutStream<TcpStream>>>;

/// Serves accepted connections, each with its own copy.
#[derive(Clone)]
pub struct ConnectionHandler {
    pub service: Service,
    pub tls: Option<TlsAcceptor>,
    pub timeouts: Arc<Timeouts>,
}

impl ConnectionHandler {
    pub async fn handle(self, tcp: TcpStream, peer: SocketAddr, shutdown: CancellationToken) {
        let tcp = self.with_write_timeout(tcp);
        let Some(acceptor) = self.tls.clone() else {
            return self.serve_http(tcp, peer, &shutdown).await;
        };
        // A client that never finishes its handshake must not delay the shutdown.
        let handshake = shutdown.run_until_cancelled(self.accept_tls(acceptor, tcp));
        if let Some(Some(stream)) = handshake.await {
            self.serve_http(stream, peer, &shutdown).await;
        }
    }

    fn with_write_timeout(&self, tcp: TcpStream) -> Tcp {
        let mut stream = TimeoutStream::new(tcp);
        stream.set_write_timeout(Some(self.timeouts.write_stall));
        Box::pin(stream)
    }

    /// Returns `None` when there is nothing to serve: the handshake failed, took too long,
    /// or was the ACME server checking the challenge certificate.
    async fn accept_tls(&self, acceptor: TlsAcceptor, tcp: Tcp) -> Option<TlsStream<Tcp>> {
        let stream = timeout(self.timeouts.tls_handshake, acceptor.accept(tcp)).await.ok()?.ok()?;
        let is_acme_validation = stream.get_ref().1.alpn_protocol() == Some(ACME_TLS_ALPN_NAME);
        (!is_acme_validation).then_some(stream)
    }

    async fn serve_http(
        &self,
        stream: impl AsyncRead + AsyncWrite + Unpin,
        peer: SocketAddr,
        shutdown: &CancellationToken,
    ) {
        let service = service_fn(|request| self.answer(request, peer));
        let connection = http1::Builder::new()
            .timer(TokioTimer::new())
            .header_read_timeout(self.timeouts.request_head)
            .max_buf_size(MAX_REQUEST_HEAD)
            .serve_connection(TokioIo::new(stream), service);
        tokio::pin!(connection);
        // Errors here mean the client left, stalled or sent an invalid request, which is routine.
        let finished = shutdown.run_until_cancelled(connection.as_mut()).await;
        if finished.is_none() {
            connection.as_mut().graceful_shutdown();
            let _ = connection.await;
        }
    }

    async fn answer(
        &self,
        request: Request<Incoming>,
        peer: SocketAddr,
    ) -> Result<Response<Body>, Infallible> {
        let response = self.service.respond(&request, self.tls.is_some()).await;
        // The query is left out because it may carry tokens.
        let (method, path, status) = (request.method(), request.uri().path(), response.status().as_u16());
        log::info(format_args!("{} {method} {path} {status}", peer.ip()));
        Ok(response)
    }
}
