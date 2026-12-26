use std::io;

use tokio::runtime::Runtime;
use tokio_util::sync::CancellationToken;

use crate::platform::StopSignals;

/// Runs `program` and returns as soon as it ends. File system calls that are still stuck,
/// for example on an unreachable network drive, are abandoned rather than waited for.
pub fn run_without_stragglers<T>(program: impl Future<Output = T>) -> io::Result<T> {
    let runtime = Runtime::new()?;
    let outcome = runtime.block_on(program);
    runtime.shutdown_background();
    Ok(outcome)
}

/// Returns a token that is cancelled by the first request of the system or the user to stop.
pub fn on_signal() -> io::Result<CancellationToken> {
    let mut signals = StopSignals::listen()?;
    let token = CancellationToken::new();
    let cancelled_by_signal = token.clone();
    tokio::spawn(async move {
        signals.next().await;
        cancelled_by_signal.cancel();
    });
    Ok(token)
}

#[cfg(test)]
mod tests;
