use std::{
    fs,
    io::{BufRead, BufReader, Read},
    net::SocketAddr,
    path::Path,
    process::{Child, ChildStdout, Command, ExitStatus, Output, Stdio},
    sync::{Arc, Mutex},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

#[cfg(unix)]
use crate::client::connect;
use crate::{
    client::{PATIENCE, get},
    system,
};

/// The real binary, killed when dropped so that a failing test leaves no process behind.
pub struct ServerProcess {
    child: Child,
    pub stdout: Option<BufReader<ChildStdout>>,
    pub address: SocketAddr,
    errors: Arc<Mutex<String>>,
    error_collector: Option<JoinHandle<()>>,
}

fn command(root: &Path, arguments: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_hearth-web"));
    command.arg(root).args(arguments);
    command
}

impl ServerProcess {
    pub fn start(root: &Path, listen: &str, arguments: &[&str]) -> Self {
        Self::start_with(&[&[root.to_str().unwrap(), "--listen", listen], arguments].concat())
    }

    pub fn start_with(arguments: &[&str]) -> Self {
        Self::spawn(Command::new(env!("CARGO_BIN_EXE_hearth-web")).args(arguments))
    }

    pub fn spawn(command: &mut Command) -> Self {
        system::prepare(command);
        let mut child = command.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        let errors = Arc::default();
        let error_collector = Some(collect_lines(child.stderr.take().unwrap(), Arc::clone(&errors)));
        let mut announcement = String::new();
        stdout.read_line(&mut announcement).unwrap();
        let address = announcement.trim().rsplit("//").next().unwrap().parse().unwrap();
        Self { child, stdout: Some(stdout), address, errors, error_collector }
    }

    pub fn stop(&self) {
        system::terminate(self.child.id());
    }

    pub fn ask_for_reload(&self) {
        system::ask_for_reload(self.child.id());
    }

    pub fn wait(&mut self) -> ExitStatus {
        let deadline = Instant::now() + PATIENCE;
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                return status;
            }
            assert!(Instant::now() < deadline, "server did not exit");
            thread::sleep(Duration::from_millis(20));
        }
    }

    /// Waits until standard error contains `wanted`.
    pub fn wait_for_error(&self, wanted: &str) {
        let deadline = Instant::now() + PATIENCE;
        while !self.errors.lock().unwrap().contains(wanted) {
            let is_in_time = Instant::now() < deadline;
            assert!(is_in_time, "no {wanted:?} on standard error: {:?}", self.errors.lock().unwrap());
            thread::sleep(Duration::from_millis(20));
        }
    }

    /// Reads standard output up to a line with `wanted`.
    pub fn wait_for_output(&mut self, wanted: &str) {
        let mut line = String::new();
        while !line.contains(wanted) {
            line.clear();
            let length = self.stdout.as_mut().unwrap().read_line(&mut line).unwrap();
            assert_ne!(length, 0, "output ended before {wanted:?}");
        }
    }

    /// Everything written to standard error; call it after [`Self::wait`].
    pub fn stderr(&mut self) -> String {
        if let Some(collector) = self.error_collector.take() {
            collector.join().unwrap();
        }
        self.errors.lock().unwrap().clone()
    }
}

/// Copies lines as they arrive, so that waiting for one of them can time out.
fn collect_lines(source: impl Read + Send + 'static, target: Arc<Mutex<String>>) -> JoinHandle<()> {
    thread::spawn(move || {
        for line in BufReader::new(source).lines().map_while(Result::ok) {
            let _ = std::io::Write::write_all(&mut std::io::stderr(), format!("DIAG {line}\n").as_bytes());
            target.lock().unwrap().push_str(&(line + "\n"));
        }
    })
}

impl Drop for ServerProcess {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub fn run_to_end(root: &Path, arguments: &[&str]) -> Output {
    command(root, arguments).output().unwrap()
}

#[test]
fn stops_cleanly_on_signals() {
    let root = tempfile::tempdir().unwrap();
    for request_stop in system::STOP_REQUESTS {
        let mut server = ServerProcess::start(root.path(), "127.0.0.1:0", &[]);
        request_stop(server.child.id());
        assert!(server.wait().success());
    }
}

#[test]
fn logs_requests_without_their_query() {
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join("a.txt"), "a").unwrap();
    let mut server = ServerProcess::start(root.path(), "127.0.0.1:0", &[]);
    get(server.address, "/a.txt?token=hunter2");
    server.stop();
    server.wait();
    let mut log = String::new();
    server.stdout.take().unwrap().read_to_string(&mut log).unwrap();
    assert!(log.contains("127.0.0.1 GET /a.txt 200"), "{log}");
    assert!(!log.contains("hunter2"));
}

#[test]
fn keeps_serving_when_the_log_reader_is_gone() {
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join("a.txt"), "a").unwrap();
    let mut server = ServerProcess::start(root.path(), "127.0.0.1:0", &[]);
    drop(server.stdout.take());
    for _ in 0..2 {
        assert_eq!(get(server.address, "/a.txt").status, 200);
    }
}

#[test]
fn reports_startup_errors() {
    let root = tempfile::tempdir().unwrap();
    let taken = ServerProcess::start(root.path(), "127.0.0.1:0", &[]);
    let missing = run_to_end(&root.path().join("missing"), &[]);
    let occupied = run_to_end(root.path(), &["--listen", &taken.address.to_string()]);
    for (output, message) in [(missing, "cannot serve"), (occupied, "cannot listen")] {
        assert_eq!(output.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&output.stderr).contains(message));
    }
}

#[test]
fn explains_the_expected_listen_address() {
    let root = tempfile::tempdir().unwrap();
    for address in ["localhost:8080", "8080"] {
        let output = run_to_end(root.path(), &["--listen", address]);
        assert_eq!(output.status.code(), Some(2));
        let message = String::from_utf8_lossy(&output.stderr);
        assert!(message.contains("IP:PORT") && message.contains("127.0.0.1:8080"), "{message}");
    }
}

#[test]
fn a_refused_acme_cache_is_not_created() {
    let parent = tempfile::tempdir().unwrap();
    let root = parent.path().join("site");
    fs::create_dir(&root).unwrap();
    let new_parts = ["site/new", "site/new/deeper", "other/../site/new"];
    for cache in new_parts.map(|part| parent.path().join(part)) {
        let output =
            run_to_end(&root, &["--acme-domain", "localhost", "--acme-cache", cache.to_str().unwrap()]);
        assert_eq!(output.status.code(), Some(1), "{}", cache.display());
        assert_eq!(fs::read_dir(&root).unwrap().count(), 0, "{}", cache.display());
        assert!(!parent.path().join("other").exists());
    }
}

#[test]
fn warns_once_when_all_connections_are_taken() {
    let root = tempfile::tempdir().unwrap();
    let mut server = ServerProcess::start(root.path(), "127.0.0.1:0", &["--max-connections", "1"]);
    for _ in 0..5 {
        assert_eq!(get(server.address, "/").status, 404);
    }
    server.stop();
    server.wait();
    let errors = server.stderr();
    assert_eq!(errors.matches("warning: all 1 connections are in use").count(), 1, "{errors}");
}

#[test]
fn writes_json_to_a_log_file_outside_the_root() {
    let parent = tempfile::tempdir().unwrap();
    let root = parent.path().join("site");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("a.txt"), "hello").unwrap();
    let inside = root.join("access.log");
    let output = run_to_end(&root, &["--access-log", inside.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(1));
    assert!(!inside.exists());

    let file = parent.path().join("access.log");
    let arguments = ["--log-format", "json", "--access-log", file.to_str().unwrap()];
    let mut server = ServerProcess::start(&root, "127.0.0.1:0", &arguments);
    get(server.address, "/a.txt?token=hunter2");
    server.stop();
    server.wait();
    system::assert_private(&file);
    let entry: serde_json::Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!((&entry["path"], &entry["bytes"]), (&"/a.txt".into(), &5.into()));
    assert_eq!((&entry["host"], &entry["protocol"]), (&"localhost".into(), &"HTTP/1.1".into()));
}

#[test]
#[cfg(unix)]
fn serves_more_visitors_than_the_initial_file_limit_allows() {
    const FEW_FILES: &str = "ulimit -S -n 32 && exec \"$0\" \"$@\"";
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join("a.txt"), "a").unwrap();
    let mut command = Command::new("sh");
    command.args(["-c", FEW_FILES, env!("CARGO_BIN_EXE_hearth-web")]);
    let server = ServerProcess::spawn(command.arg(root.path()).args(["--listen", "127.0.0.1:0"]));
    let _idle: Vec<_> = (0..40).map(|_| connect(server.address)).collect();
    assert_eq!(get(server.address, "/a.txt").status, 200);
}
