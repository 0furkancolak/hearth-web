use std::process::ExitCode;

use clap::Parser;
use hearth_web::{cli::Args, log, server::Server, shutdown};

#[tokio::main]
async fn main() -> ExitCode {
    match run(Args::parse()).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            log::error(format_args!("{error:#}"));
            ExitCode::FAILURE
        }
    }
}

async fn run(args: Args) -> anyhow::Result<()> {
    let shutdown = shutdown::on_signal()?;
    let server = Server::bind(args.into_config()?).await?;
    server.run(shutdown).await;
    Ok(())
}
