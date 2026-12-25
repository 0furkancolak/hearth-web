use std::{fs, os::unix::fs::PermissionsExt, sync::Arc};

use hyper::Request;

use super::{AccessLog, AccessLogOptions, Entry, LogFormat, PendingEntry};

fn log_one(log: &Arc<AccessLog>, path: &str) {
    let request =
        Request::get(format!("{path}?token=hunter2")).header("host", "\"quoted\".test:1").body(()).unwrap();
    let mut pending = PendingEntry::new(Entry::begin(&request, [127, 0, 0, 1].into()), 200, log.clone());
    pending.add_bytes(3);
    pending.add_bytes(4);
}

#[test]
fn writes_json_lines_to_a_private_file_and_follows_rotation() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("access.log");
    let options = AccessLogOptions { format: LogFormat::Json, file: Some(path.clone()) };
    let log = Arc::new(AccessLog::open(options).unwrap());
    assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    log_one(&log, "/a%22b");
    let line = fs::read_to_string(&path).unwrap();
    let entry: serde_json::Value = serde_json::from_str(&line).unwrap();
    assert_eq!(
        (&entry["path"], &entry["status"], &entry["bytes"]),
        (&"/a%22b".into(), &200.into(), &7.into())
    );
    assert_eq!((&entry["address"], &entry["method"]), (&"127.0.0.1".into(), &"GET".into()));
    assert!(entry["time"].is_f64() && entry["duration_ms"].is_f64());
    assert!(!line.contains("hunter2"));

    fs::rename(&path, directory.path().join("access.log.1")).unwrap();
    log.reopen();
    log_one(&log, "/b");
    assert!(fs::read_to_string(&path).unwrap().contains("/b"));
}

#[test]
fn text_lines_are_short() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("access.log");
    let options = AccessLogOptions { format: LogFormat::Text, file: Some(path.clone()) };
    log_one(&Arc::new(AccessLog::open(options).unwrap()), "/a");
    assert_eq!(fs::read_to_string(&path).unwrap(), "127.0.0.1 GET /a 200\n");
}
