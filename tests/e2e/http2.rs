use std::{fs, fs::File, sync::Arc, time::Duration};

use bytes::Bytes;
use hearth_web::config::Config;
use http_body_util::{BodyExt, Empty};
use hyper::{Request, Response, Version, body::Incoming, client::conn::http2};
use hyper_util::rt::{TokioExecutor, TokioIo};
use tokio::{
    net::TcpStream,
    runtime::Runtime,
    task::JoinHandle,
    time::{sleep, timeout},
};
use tokio_rustls::TlsConnector;

use crate::{
    client::PATIENCE,
    server::TestServer,
    tls::{Fixture, client_config},
};

const SHORT: Duration = Duration::from_millis(300);
/// More than any flow control window of the client.
const HUGE: u64 = 256 * 1024 * 1024;

struct Client {
    sender: http2::SendRequest<Empty<Bytes>>,
    /// Ends when the server closes the connection.
    connection: JoinHandle<()>,
}

impl Client {
    async fn connect(server: &TestServer, fixture: &Fixture) -> Self {
        let mut config = client_config(&fixture.certificate);
        config.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
        let tcp = TcpStream::connect(server.address).await.unwrap();
        let name = "localhost".try_into().unwrap();
        let stream = TlsConnector::from(Arc::new(config)).connect(name, tcp).await.unwrap();
        assert_eq!(stream.get_ref().1.alpn_protocol(), Some(b"h2".as_slice()));
        let handshake = http2::handshake(TokioExecutor::new(), TokioIo::new(stream));
        let (sender, connection) = handshake.await.unwrap();
        Self { sender, connection: tokio::spawn(async move { drop(connection.await) }) }
    }

    async fn get(&mut self, target: &str) -> Response<Incoming> {
        let request = Request::get(format!("https://localhost{target}")).body(Empty::new()).unwrap();
        self.sender.ready().await.unwrap();
        timeout(PATIENCE, self.sender.send_request(request)).await.unwrap().unwrap()
    }
}

async fn text(response: Response<Incoming>) -> String {
    let body = timeout(PATIENCE, response.into_body().collect()).await.unwrap().unwrap();
    String::from_utf8(body.to_bytes().to_vec()).unwrap()
}

fn start(adjust: impl FnOnce(&mut Config)) -> (Fixture, TestServer, Runtime) {
    let fixture = Fixture::new();
    File::create(fixture.path("site/huge.bin")).unwrap().set_len(HUGE).unwrap();
    fs::write(fixture.path("site/.env"), "secret").unwrap();
    let mut config = fixture.secure_config();
    adjust(&mut config);
    let server = TestServer::start(config);
    (fixture, server, Runtime::new().unwrap())
}

#[test]
fn serves_files_with_the_same_rules() {
    let (fixture, server, runtime) = start(|_| {});
    runtime.block_on(async {
        let mut client = Client::connect(&server, &fixture).await;
        let response = client.get("/").await;
        assert_eq!((response.status().as_u16(), response.version()), (200, Version::HTTP_2));
        assert_eq!(text(response).await, "secure");
        assert_eq!(client.get("/.env").await.status(), 404);
        assert_eq!(client.get("/%2e%2e/cert.pem").await.status(), 400);
    });
}

#[test]
fn responses_share_the_connection_limit() {
    let (fixture, server, runtime) = start(|config| config.max_connections = 2);
    runtime.block_on(async {
        let mut client = Client::connect(&server, &fixture).await;
        let first = client.get("/huge.bin").await;
        let second = client.get("/huge.bin").await;
        let request = Request::get("https://localhost/").body(Empty::new()).unwrap();
        let mut waiting = Box::pin(client.sender.send_request(request));
        assert!(timeout(SHORT, waiting.as_mut()).await.is_err(), "answered beyond the limit");
        drop(first);
        assert_eq!(timeout(PATIENCE, waiting).await.unwrap().unwrap().status(), 200);
        drop(second);
    });
}

#[test]
fn idle_connections_are_closed() {
    let (fixture, server, runtime) = start(|config| config.timeouts.request_head = SHORT);
    runtime.block_on(async {
        let mut client = Client::connect(&server, &fixture).await;
        assert_eq!(text(client.get("/").await).await, "secure");
        timeout(PATIENCE, client.connection).await.expect("closed by the server").unwrap();
    });
}

#[test]
fn clients_that_stop_reading_a_stream_are_dropped() {
    let (fixture, server, runtime) = start(|config| config.timeouts.write_stall = SHORT);
    runtime.block_on(async {
        let mut client = Client::connect(&server, &fixture).await;
        let _unread = client.get("/huge.bin").await;
        timeout(PATIENCE, client.connection).await.expect("closed by the server").unwrap();
    });
}

#[test]
fn slow_but_reading_clients_are_kept() {
    let (fixture, server, runtime) = start(|config| {
        config.timeouts.write_stall = SHORT * 2;
        config.timeouts.request_head = SHORT;
    });
    runtime.block_on(async {
        let mut client = Client::connect(&server, &fixture).await;
        let mut body = client.get("/huge.bin").await.into_body();
        for _ in 0..8 {
            let mut received = 0;
            while received < 4 * 1024 * 1024 {
                received += body.frame().await.unwrap().unwrap().into_data().unwrap().len();
            }
            sleep(SHORT / 2).await;
        }
        assert!(!client.connection.is_finished());
    });
}

#[test]
fn shutdown_closes_idle_connections_at_once() {
    let (fixture, server, runtime) = start(|_| {});
    runtime.block_on(async {
        let mut client = Client::connect(&server, &fixture).await;
        assert_eq!(client.get("/").await.status(), 200);
        server.request_shutdown();
        timeout(PATIENCE / 2, client.connection).await.expect("closed by the server").unwrap();
    });
    server.join();
}
