use std::{pin::Pin, time::Duration};

use http_body_util::BodyExt;
use tokio::time::sleep;

use super::{Activity, TrackedBody, Verdict};
use crate::body;

const LIMIT: Duration = Duration::from_millis(20);
const LONGER: Duration = Duration::from_millis(40);
const NEVER: Duration = Duration::from_secs(60);

#[tokio::test]
async fn a_connection_without_requests_becomes_idle() {
    let activity = Activity::new();
    let request = activity.begin();
    sleep(LONGER).await;
    assert_eq!(activity.verdict(LIMIT, LIMIT), Verdict::Healthy);
    drop(request);
    assert_eq!(activity.verdict(LIMIT, LIMIT), Verdict::Healthy);
    sleep(LONGER).await;
    assert_eq!(activity.verdict(LIMIT, LIMIT), Verdict::Idle);
}

#[tokio::test]
async fn unread_data_is_a_stall_but_a_quiet_source_is_not() {
    let activity = Activity::new();
    let mut body = TrackedBody::new(body::stream(tokio::io::repeat(0)), activity.begin(), None, None);
    sleep(LONGER).await;
    assert_eq!(activity.verdict(NEVER, LIMIT), Verdict::Stalled, "never asked for data");
    body.frame().await.unwrap().unwrap();
    sleep(LONGER).await;
    assert_eq!(activity.verdict(NEVER, LIMIT), Verdict::Stalled, "stopped asking for data");
    drop(body);

    let (reader, _quiet_writer) = tokio::io::duplex(1);
    let mut body = TrackedBody::new(body::stream(reader), activity.begin(), None, None);
    let mut frame = Box::pin(body.frame());
    futures_util::future::poll_immediate(Pin::new(&mut frame)).await;
    sleep(LONGER).await;
    assert_eq!(activity.verdict(NEVER, LIMIT), Verdict::Healthy);
}
