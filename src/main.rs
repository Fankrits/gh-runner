use std::process::ExitCode;

use clap::Parser;
use gh_runner::{cli::Cli, commands};

#[tokio::main]
async fn main() -> ExitCode {
    match commands::dispatch(Cli::parse()).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}
