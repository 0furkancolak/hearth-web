//! Commands that do their work and end, instead of serving.

use std::io::{self, IsTerminal};

use crate::{auth, cli::Command, log};

pub fn run(command: Command) -> anyhow::Result<()> {
    match command {
        Command::HashPassword { name } => {
            let line = auth::hash_password(&name, &read_password()?)?;
            log::info(format_args!("{line}"));
            Ok(())
        }
    }
}

/// Reads without showing the password on a terminal, or one line from a pipe.
fn read_password() -> io::Result<String> {
    if io::stdin().is_terminal() {
        return rpassword::prompt_password("Password: ");
    }
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    Ok(line.trim_end_matches(['\r', '\n']).to_owned())
}
