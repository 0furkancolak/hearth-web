use std::{io, net::SocketAddr, sync::Arc, time::Duration};

use anyhow::Context;
use tokio::{
    net::{TcpListener, TcpStream},
    sync::{AcquireError, OwnedSemaphorePermit, Semaphore},
    task::JoinSet,
    time::{Instant, sleep, timeout},
};
use tokio_util::sync::CancellationToken;

use crate::{connection::ConnectionHandler, log};

/// Pause after a failed accept, typically because the process ran out of file descriptors.
const ACCEPT_RETRY_DELAY: Duration = Duration::from_millis(100);
/// Keeps a busy server from flooding the log with the same warning.
const FULL_WARNING_INTERVAL: Duration = Duration::from_secs(60);

/// A listening address together with everything needed to serve its visitors.
pub struct Endpoint {
    pub listener: TcpListener,
    pub handler: ConnectionHandler,
    pub max_connections: u16,
}

pub async fn listen(address: SocketAddr) -> anyhow::Result<TcpListener> {
    TcpListener::bind(address).await.with_context(|| format!("cannot listen on {address}"))
}

impl Endpoint {
    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.listener.local_addr()
    }

    /// Serves until `shutdown` is cancelled, then lets active responses finish within the grace period.
    pub async fn serve(self, shutdown: CancellationToken) {
        let grace = self.handler.timeouts.shutdown_grace;
        let mut connections = JoinSet::new();
        shutdown.run_until_cancelled(self.accept_forever(&mut connections, &shutdown)).await;
        drop(self.listener);
        // Whatever outlives the grace period is aborted when the set is dropped.
        let _ = timeout(grace, wait_for_all(&mut connections)).await;
    }

    async fn accept_forever(&self, connections: &mut JoinSet<()>, shutdown: &CancellationToken) {
        let slots = Arc::new(Semaphore::new(self.max_connections.into()));
        let mut last_warning = None;
        // The semaphore is never closed, so acquiring only ends with the server.
        while let Ok(slot) = self.acquire_slot(&slots, &mut last_warning).await {
            let (tcp, peer) = self.accept().await;
            let (handler, shutdown) = (self.handler.clone(), shutdown.clone());
            connections.spawn(async move {
                handler.handle(tcp, peer, shutdown).await;
                drop(slot);
            });
            discard_finished(connections);
        }
    }

    async fn acquire_slot(
        &self,
        slots: &Arc<Semaphore>,
        last_warning: &mut Option<Instant>,
    ) -> Result<OwnedSemaphorePermit, AcquireError> {
        let is_full = slots.available_permits() == 0;
        let warned_recently = last_warning.is_some_and(|time| time.elapsed() < FULL_WARNING_INTERVAL);
        if is_full && !warned_recently {
            let limit = self.max_connections;
            log::warning(format_args!(
                "all {limit} connections are in use, new clients wait; see --max-connections"
            ));
            *last_warning = Some(Instant::now());
        }
        slots.clone().acquire_owned().await
    }

    async fn accept(&self) -> (TcpStream, SocketAddr) {
        loop {
            match self.listener.accept().await {
                Ok(accepted) => return accepted,
                Err(error) => {
                    log::error(format_args!("cannot accept connection: {error}"));
                    sleep(ACCEPT_RETRY_DELAY).await;
                }
            }
        }
    }
}

/// Frees the results of finished connections, which would otherwise pile up.
fn discard_finished(connections: &mut JoinSet<()>) {
    while connections.try_join_next().is_some() {}
}

async fn wait_for_all(connections: &mut JoinSet<()>) {
    while connections.join_next().await.is_some() {}
}
