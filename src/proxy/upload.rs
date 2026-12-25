use std::{
    io::{self, ErrorKind},
    pin::Pin,
    task::{Context, Poll},
    time::Duration,
};

use bytes::Bytes;
use hyper::body::{Body as HttpBody, Frame, Incoming, SizeHint};
use tokio::{
    sync::oneshot,
    time::{Instant, Sleep, sleep},
};

/// A request body on its way to the other service. It fails when the visitor stops sending.
pub struct Upload {
    body: Incoming,
    stall_limit: Duration,
    stalled: Pin<Box<Sleep>>,
    /// Dropped together with the body, which tells the receiver that the upload is over.
    _finished: oneshot::Sender<()>,
}

impl Upload {
    pub fn new(body: Incoming, stall_limit: Duration) -> (Self, impl Future<Output = ()>) {
        let (finished, receiver) = oneshot::channel();
        let upload = Self { body, stall_limit, stalled: Box::pin(sleep(stall_limit)), _finished: finished };
        (upload, async {
            let _ = receiver.await;
        })
    }
}

impl HttpBody for Upload {
    type Data = Bytes;
    type Error = io::Error;

    fn poll_frame(mut self: Pin<&mut Self>, cx: &mut Context) -> Poll<Option<io::Result<Frame<Bytes>>>> {
        if let Poll::Ready(frame) = Pin::new(&mut self.body).poll_frame(cx) {
            let deadline = Instant::now() + self.stall_limit;
            self.stalled.as_mut().reset(deadline);
            return Poll::Ready(frame.map(|frame| frame.map_err(io::Error::other)));
        }
        self.stalled.as_mut().poll(cx).map(|()| Some(Err(ErrorKind::TimedOut.into())))
    }

    fn is_end_stream(&self) -> bool {
        self.body.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.body.size_hint()
    }
}
