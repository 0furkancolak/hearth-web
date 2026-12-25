use std::process::ExitCode;

use clap::Parser;
use hearth_web::{cli::Args, command, file_limit, hangup::Hangups, log, server::Server, shutdown};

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
    file_limit::raise();
    let shutdown = shutdown::on_signal()?;
    let settings = args.config.clone();
    let server = Server::bind(args.into_config()?).await?;
    if settings.is_some() || server.logs_to_file() {
        let hangups = Hangups::listen()?;
        tokio::spawn(hangups.follow(server.reloader(), settings, shutdown.clone()));
    }
    server.run(shutdown).await;
    Ok(())
}
