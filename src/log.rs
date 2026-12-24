use std::{
    fmt::Arguments,
    io::{self, Write},
};

/// Writes a line to standard output. A closed pipe must not take the server down,
/// so write errors are ignored where `println!` would panic.
pub fn info(message: Arguments) {
    let _ = writeln!(io::stdout(), "{message}");
}

/// Reports a condition that needs attention but does not stop anything.
pub fn warning(message: Arguments) {
    let _ = writeln!(io::stderr(), "warning: {message}");
}

/// Writes a line to standard error, ignoring write errors for the same reason as [`info`].
pub fn error(message: Arguments) {
    let _ = writeln!(io::stderr(), "error: {message}");
}
