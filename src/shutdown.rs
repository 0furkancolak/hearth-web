use std::io;

use tokio::{
    runtime::Runtime,
    signal::unix::{SignalKind, signal},
};
use tokio_util::sync::CancellationToken;

/// Runs `program` and returns as soon as it ends. File system calls that are still stuck,
/// for example on an unreachable network drive, are abandoned rather than waited for.
pub fn run_without_stragglers<T>(program: impl Future<Output = T>) -> io::Result<T> {
    let runtime = Runtime::new()?;
    let outcome = runtime.block_on(program);
    runtime.shutdown_background();
    Ok(outcome)
}

/// Returns a token that is cancelled by the first SIGINT or SIGTERM.
pub fn on_signal() -> io::Result<CancellationToken> {
    let mut interrupt = signal(SignalKind::interrupt())?;
    let mut terminate = signal(SignalKind::terminate())?;
    let token = CancellationToken::new();
    let cancelled_by_signal = token.clone();
    tokio::spawn(async move {
        tokio::select! {
            _ = interrupt.recv() => {}
            _ = terminate.recv() => {}
        }
        cancelled_by_signal.cancel();
    });
    Ok(token)
}

#[cfg(test)]
mod tests;
