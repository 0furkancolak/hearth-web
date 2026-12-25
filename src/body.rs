use std::{
    io::{self, ErrorKind},
    pin::Pin,
    task::{Context, Poll, ready},
};

use bytes::Bytes;
use futures_util::TryStreamExt;
use http_body_util::{BodyExt, Empty, Full, StreamBody, combinators::UnsyncBoxBody};
use hyper::body::Frame;
use tokio::io::{AsyncRead, AsyncReadExt, ReadBuf, Take};
use tokio_util::io::ReaderStream;

const CHUNK: usize = 64 * 1024;

pub type Body = UnsyncBoxBody<Bytes, io::Error>;

pub fn empty() -> Body {
    Empty::new().map_err(|never| match never {}).boxed_unsync()
}

pub fn text(text: String) -> Body {
    bytes(text.into_bytes())
}

pub fn bytes(bytes: Vec<u8>) -> Body {
    Full::new(Bytes::from(bytes)).map_err(|never| match never {}).boxed_unsync()
}

pub fn stream(reader: impl AsyncRead + Send + 'static) -> Body {
    StreamBody::new(ReaderStream::with_capacity(reader, CHUNK).map_ok(Frame::data)).boxed_unsync()
}

/// Reads exactly the announced number of bytes. A file that grows is cut off, and one that
/// shrinks is an error, so that the connection breaks instead of a short copy looking complete.
pub struct ExactLength<R> {
    inner: Take<R>,
}

impl<R: AsyncRead + Unpin> ExactLength<R> {
    pub fn new(reader: R, length: u64) -> Self {
        Self { inner: reader.take(length) }
    }
}

impl<R: AsyncRead + Unpin> AsyncRead for ExactLength<R> {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context, buffer: &mut ReadBuf) -> Poll<io::Result<()>> {
        let filled_before = buffer.filled().len();
        ready!(Pin::new(&mut self.inner).poll_read(cx, buffer))?;
        let reached_end = buffer.filled().len() == filled_before && buffer.remaining() > 0;
        if reached_end && self.inner.limit() > 0 {
            return Poll::Ready(Err(ErrorKind::UnexpectedEof.into()));
        }
        Poll::Ready(Ok(()))
    }
}
