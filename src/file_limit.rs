//! Allows the process more open files. macOS starts programs with a limit of 256, which is less
//! than the default number of connections can need together with their files.

use std::io;

use crate::log;

/// `OPEN_MAX` of macOS, the largest value that `setrlimit` documents as accepted there.
/// shortcut: enough for about 3000 connections, a higher `--max-connections` needs `ulimit -n`.
const WANTED: libc::rlim_t = 10_240;

pub fn raise() {
    if let Err(error) = try_raise() {
        log::warning(format_args!("cannot raise the limit on open files: {error}"));
    }
}

fn try_raise() -> io::Result<()> {
    let mut limit = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
    // SAFETY: the pointer refers to a valid `rlimit` for the duration of the call.
    if unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let raised = WANTED.min(limit.rlim_max);
    if limit.rlim_cur >= raised {
        return Ok(());
    }
    limit.rlim_cur = raised;
    // SAFETY: as above; the call only reads the value.
    if unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &limit) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
