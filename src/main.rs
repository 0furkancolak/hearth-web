use std::process::ExitCode;

use clap::Parser;
use hearth_web::{cli::Args, command, log, server::Server, shutdown};

fn main() -> ExitCode {
    match run(Args::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            log::error(format_args!("{error:#}"));
            ExitCode::FAILURE
        }
    }
}

fn run(args: Args) -> anyhow::Result<()> {
    if let Some(command) = args.command {
        return command::run(command);
    }
    shutdown::run_without_stragglers(serve(args))?
}

async fn serve(args: Args) -> anyhow::Result<()> {
    let shutdown = shutdown::on_signal()?;
    let server = Server::bind(args.into_config()?).await?;
    server.run(shutdown).await;
    Ok(())
}
