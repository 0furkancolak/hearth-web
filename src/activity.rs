//! Tracks what the requests of one connection are doing. HTTP/2 needs this because its streams
//! have their own flow control, so a stalled or idle client is not visible on the socket.

use std::{
    collections::HashMap,
    io,
    pin::Pin,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    task::{Context, Poll},
    time::Duration,
};

use bytes::Bytes;
use hyper::body::{Body as HttpBody, Frame, SizeHint};
use tokio::{sync::OwnedSemaphorePermit, time::Instant};

use crate::{access_log::PendingEntry, body::Body};

pub struct Activity {
    state: Mutex<State>,
}

struct State {
    active: usize,
    idle_since: Instant,
    next_id: u64,
    /// When each response handed out data that the client has not made room for since.
    unread_since: HashMap<u64, Instant>,
}

#[derive(Debug, PartialEq)]
pub enum Verdict {
    Healthy,
    Idle,
    Stalled,
}

impl Activity {
    pub fn new() -> Arc<Self> {
        let state = State { active: 0, idle_since: Instant::now(), next_id: 0, unread_since: HashMap::new() };
        Arc::new(Self { state: Mutex::new(state) })
    }

    pub fn begin(self: &Arc<Self>) -> ActiveRequest {
        let mut state = self.state();
        state.active += 1;
        state.next_id += 1;
        ActiveRequest { id: state.next_id, activity: self.clone() }
    }

    pub fn verdict(&self, idle_limit: Duration, stall_limit: Duration) -> Verdict {
        let state = self.state();
        if state.active == 0 && state.idle_since.elapsed() > idle_limit {
            Verdict::Idle
        } else if state.unread_since.values().any(|since| since.elapsed() > stall_limit) {
            Verdict::Stalled
        } else {
            Verdict::Healthy
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Counts as activity until dropped.
pub struct ActiveRequest {
    id: u64,
    activity: Arc<Activity>,
}

impl ActiveRequest {
    fn handed_out_data(&self) {
        self.activity.state().unread_since.insert(self.id, Instant::now());
    }

    fn was_asked_for_data(&self) {
        self.activity.state().unread_since.remove(&self.id);
    }
}

impl Drop for ActiveRequest {
    fn drop(&mut self) {
        let mut state = self.activity.state();
        state.unread_since.remove(&self.id);
        state.active -= 1;
        if state.active == 0 {
            state.idle_since = Instant::now();
        }
    }
}

/// A response body that reports its progress. Being polled means the client has room for more,
/// so waiting for a slow source is never mistaken for a stalled client.
pub struct TrackedBody {
    inner: Body,
    request: ActiveRequest,
    log_entry: Option<PendingEntry>,
    /// Held until the response ends, which bounds the number of open files.
    _slot: Option<OwnedSemaphorePermit>,
}

impl TrackedBody {
    pub fn new(
        inner: Body,
        request: ActiveRequest,
        log_entry: Option<PendingEntry>,
        slot: Option<OwnedSemaphorePermit>,
    ) -> Self {
        // A client that never opens its window never polls the body at all.
        request.handed_out_data();
        Self { inner, request, log_entry, _slot: slot }
    }
}

impl HttpBody for TrackedBody {
    type Data = Bytes;
    type Error = io::Error;

    fn poll_frame(mut self: Pin<&mut Self>, cx: &mut Context) -> Poll<Option<io::Result<Frame<Bytes>>>> {
        self.request.was_asked_for_data();
        let polled = Pin::new(&mut self.inner).poll_frame(cx);
        if let Poll::Ready(Some(Ok(frame))) = &polled {
            self.request.handed_out_data();
            if let (Some(entry), Some(data)) = (&mut self.log_entry, frame.data_ref()) {
                entry.add_bytes(data.len());
            }
        }
        polled
    }

    fn is_end_stream(&self) -> bool {
        self.inner.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.inner.size_hint()
    }
}

#[cfg(test)]
mod tests;
