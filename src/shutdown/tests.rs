use std::{
    thread::sleep,
    time::{Duration, Instant},
};

use super::run_without_stragglers;

#[test]
fn stuck_blocking_work_does_not_delay_the_exit() {
    const STUCK: Duration = Duration::from_secs(30);
    let started = Instant::now();
    run_without_stragglers(async {
        let (send, running) = tokio::sync::oneshot::channel();
        tokio::task::spawn_blocking(move || {
            let _ = send.send(());
            sleep(STUCK);
        });
        running.await.unwrap();
    })
    .unwrap();
    assert!(started.elapsed() < STUCK / 2);
}
