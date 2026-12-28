// Command-line entry: parse argv and dispatch to one subcommand.
use std::process::ExitCode;

use anyhow::Result;

use crate::cli::args::{self, CliArgs, Command};
use crate::cli::commands;

pub fn run() -> Result<ExitCode> {
    let argv: Vec<String> = std::env::args().collect();
    let args = match args::parse(&argv) {
        Ok(a) => a,
        Err(err) => {
            eprintln!("{err}");
            return Ok(ExitCode::from(2));
        }
    };
    dispatch(&args)
}

fn dispatch(args: &CliArgs) -> Result<ExitCode> {
    match args.command {
        Command::Init => commands::init::run(args),
        Command::Check => commands::check::run(args),
        Command::Play => commands::play::run(args),
        Command::Fmt => commands::format::run(args),
        Command::Rehearsal => commands::rehearsal::run(args),
        Command::Explain => commands::explain::run(args),
        Command::None => Ok(ExitCode::from(2)),
    }
}
