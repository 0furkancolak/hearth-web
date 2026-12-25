//! Tells open pages to reload when a file of the site changes. Meant for development.

use std::{
    convert::Infallible,
    fs::File,
    io::{self, Read},
    sync::{Arc, Mutex, PoisonError, Weak},
    time::{Duration, Instant},
};

use bytes::Bytes;
use futures_util::stream::{self, Stream, StreamExt};
use http_body_util::{BodyExt, StreamBody};
use hyper::{
    Method, Response, StatusCode,
    body::Frame,
    header::{CACHE_CONTROL, CONTENT_LENGTH, CONTENT_TYPE, HeaderValue},
};
use tokio::{
    sync::watch,
    time::{sleep, timeout},
};
use tokio_util::{sync::CancellationToken, task::AbortOnDropHandle};

use crate::{
    body::{self, Body},
    request_path::RequestPath,
    respond::{header_value, method_not_allowed},
    site::{OpenFile, Site},
};

/// Below a name that sites do not use for themselves, and served from the same origin so that
/// a strict Content-Security-Policy still allows it.
const RESERVED: [&str; 2] = [".well-known", "hearth-web"];
const SCRIPT_NAME: &str = "reload.js";
const CHANGES_NAME: &str = "changes";
const SCRIPT: &str = include_str!("live_reload/reload.js");
const SCRIPT_TAG: &str = "\n<script src=\"/.well-known/hearth-web/reload.js\" defer></script>\n";

const MIN_SCAN_PAUSE: Duration = Duration::from_millis(300);
/// Keeps scanning a large site below a tenth of one processor core.
const PAUSE_PER_SCAN_TIME: u32 = 10;
/// Makes connections of vanished browsers fail.
const KEEP_ALIVE: Duration = Duration::from_secs(15);
/// Larger pages are sent unchanged instead of being held in memory.
const MAX_PAGE_LENGTH: u64 = 8 * 1024 * 1024;

pub struct LiveReload {
    site: Arc<Site>,
    /// Shared by all open pages and gone with the last of them.
    watcher: Mutex<Weak<Watcher>>,
    stopped: CancellationToken,
}

struct Watcher {
    fingerprint: watch::Receiver<u64>,
    _scanning: AbortOnDropHandle<()>,
}

impl LiveReload {
    pub fn new(site: Arc<Site>) -> Self {
        Self { site, watcher: Mutex::default(), stopped: CancellationToken::new() }
    }

    /// Ends the streams of all open pages. They would otherwise delay a shutdown.
    pub fn stop(&self) {
        self.stopped.cancel();
    }

    /// Answers the requests that the injected script causes.
    pub async fn respond(&self, path: &RequestPath, method: &Method) -> Option<Response<Body>> {
        let [first, second, name] = path.segments() else {
            return None;
        };
        if [first, second] != RESERVED {
            return None;
        }
        match name.as_str() {
            SCRIPT_NAME | CHANGES_NAME if method != Method::GET => Some(method_not_allowed()),
            SCRIPT_NAME => Some(uncached(body::text(SCRIPT.to_owned()), "text/javascript; charset=utf-8")),
            CHANGES_NAME => Some(uncached(self.changes().await, "text/event-stream")),
            _ => None,
        }
    }

    async fn changes(&self) -> Body {
        let events = events(self.watcher().await).take_until(self.stopped.clone().cancelled_owned());
        let frames = events.map(|text| Ok::<_, Infallible>(Frame::data(Bytes::from(text))));
        StreamBody::new(frames).map_err(|never| match never {}).boxed_unsync()
    }

    async fn watcher(&self) -> Arc<Watcher> {
        if let Some(watcher) = self.lock().upgrade() {
            return watcher;
        }
        let first = fingerprint(self.site.clone()).await;
        let mut shared = self.lock();
        // Another page may have been faster during the first scan.
        shared.upgrade().unwrap_or_else(|| {
            let watcher = Arc::new(Watcher::start(self.site.clone(), first));
            *shared = Arc::downgrade(&watcher);
            watcher
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Weak<Watcher>> {
        self.watcher.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Watcher {
    fn start(site: Arc<Site>, first: u64) -> Self {
        let (sender, fingerprint) = watch::channel(first);
        let scanning = tokio::spawn(scan_forever(site, sender));
        Self { fingerprint, _scanning: AbortOnDropHandle::new(scanning) }
    }
}

async fn scan_forever(site: Arc<Site>, sender: watch::Sender<u64>) {
    let mut pause = MIN_SCAN_PAUSE;
    loop {
        sleep(pause).await;
        let started = Instant::now();
        let current = fingerprint(site.clone()).await;
        pause = MIN_SCAN_PAUSE.max(started.elapsed() * PAUSE_PER_SCAN_TIME);
        sender.send_if_modified(|last| std::mem::replace(last, current) != current);
    }
}

async fn fingerprint(site: Arc<Site>) -> u64 {
    tokio::task::spawn_blocking(move || site.fingerprint()).await.unwrap_or_default()
}

/// Announces the current state first. A page that reconnects after a restart of the server
/// notices from it what changed in between.
fn events(watcher: Arc<Watcher>) -> impl Stream<Item = String> + Send {
    let mut fingerprint = watcher.fingerprint.clone();
    fingerprint.mark_changed();
    stream::unfold((watcher, fingerprint), async |(watcher, mut fingerprint)| {
        let text = match timeout(KEEP_ALIVE, fingerprint.changed()).await {
            Ok(Ok(())) => format!("data: {:x}\n\n", *fingerprint.borrow_and_update()),
            Ok(Err(_)) => return None,
            Err(_) => ":\n\n".to_owned(),
        };
        Some((text, (watcher, fingerprint)))
    })
}

/// Whether a file is a page that can carry the script.
pub fn is_page(file: &OpenFile) -> bool {
    file.content_type.starts_with("text/html") && file.length <= MAX_PAGE_LENGTH
}

/// Sends a whole page with the script. It has no validators, because it differs from the file.
pub async fn send_page(file: OpenFile, status: StatusCode, method: &Method) -> io::Result<Response<Body>> {
    let content_type = header_value(&file.content_type)?;
    let mut page =
        tokio::task::spawn_blocking(move || read_limited(file.file)).await.map_err(io::Error::other)??;
    page.extend_from_slice(SCRIPT_TAG.as_bytes());
    let length = page.len();
    let mut response = Response::new(if method == Method::HEAD { body::empty() } else { body::bytes(page) });
    *response.status_mut() = status;
    let headers = response.headers_mut();
    headers.insert(CONTENT_TYPE, content_type);
    headers.insert(CONTENT_LENGTH, length.into());
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(response)
}

pub fn add_script(html: &mut String) {
    html.push_str(SCRIPT_TAG);
}

fn read_limited(file: File) -> io::Result<Vec<u8>> {
    let mut page = Vec::new();
    // The file may have grown since its length was checked.
    file.take(MAX_PAGE_LENGTH).read_to_end(&mut page)?;
    Ok(page)
}

fn uncached(body: Body, content_type: &'static str) -> Response<Body> {
    let mut response = Response::new(body);
    response.headers_mut().insert(CONTENT_TYPE, HeaderValue::from_static(content_type));
    response.headers_mut().insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}
