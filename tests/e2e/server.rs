use std::{
    net::SocketAddr,
    path::Path,
    sync::mpsc,
    thread::{self, JoinHandle},
};

use hearth_web::{
    access_log::AccessLogOptions,
    config::{Config, SiteConfig, Timeouts, TlsMode, Welcome},
    server::Server,
};
use tokio_util::sync::CancellationToken;

/// A server running in this process, stopped when dropped.
pub struct TestServer {
    pub address: SocketAddr,
    shutdown: CancellationToken,
    thread: Option<JoinHandle<()>>,
}

pub fn config(root: &Path) -> Config {
    Config {
        source: None,
        sites: vec![SiteConfig::new(root.to_owned())],
        listen: "127.0.0.1:0".parse().unwrap(),
        tls: TlsMode::Off,
        redirect_http: None,
        max_connections: 100,
        access_log: AccessLogOptions::default(),
        welcome: Welcome::default(),
        timeouts: Timeouts::default(),
    }
}

impl TestServer {
    pub fn start(config: Config) -> Self {
        let shutdown = CancellationToken::new();
        let stop = shutdown.clone();
        let (send_address, address) = mpsc::channel();
        let thread = thread::spawn(move || {
            let runtime = tokio::runtime::Runtime::new().unwrap();
            runtime.block_on(async {
                let server = Server::bind(config).await.unwrap();
                send_address.send(server.local_addr().unwrap()).unwrap();
                server.run(stop).await;
            });
        });
        Self { address: address.recv().unwrap(), shutdown, thread: Some(thread) }
    }

    pub fn serving(root: &Path) -> Self {
        Self::start(config(root))
    }

    pub fn request_shutdown(&self) {
        self.shutdown.cancel();
    }

    /// Waits until every connection is finished or aborted.
    pub fn join(mut self) {
        self.stop();
    }

    fn stop(&mut self) {
        self.shutdown.cancel();
        if let Some(thread) = self.thread.take() {
            let outcome = thread.join();
            assert!(outcome.is_ok() || thread::panicking(), "server thread panicked");
        }
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.stop();
    }
}
