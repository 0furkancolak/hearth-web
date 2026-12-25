//! Commands that do their work and end, instead of serving.

use std::io::{self, IsTerminal, Write};

use clap::CommandFactory;

use crate::{
    auth,
    cli::{Args, Command},
    log, server,
    settings::Settings,
};

pub fn run(command: Command) -> anyhow::Result<()> {
    match command {
        Command::HashPassword { name } => {
            // Nobody should have to type a password only to learn that the name is wrong.
            auth::check_name(&name)?;
            let line = auth::hash_password(&name, &read_password()?)?;
            log::info(format_args!("{line}"));
        }
        Command::Check { file } => {
            server::check(Settings::read(&file)?)?;
            log::info(format_args!("{} is fine", file.display()));
        }
        Command::Completions { shell } => {
            // Collected first because the generator panics when a pipe is closed early.
            let mut script = Vec::new();
            clap_complete::generate(shell, &mut Args::command(), env!("CARGO_PKG_NAME"), &mut script);
            io::stdout().write_all(&script)?;
        }
    }
    Ok(())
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
