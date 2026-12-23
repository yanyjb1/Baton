// Subcommand dispatch table.
pub mod check;
pub mod explain;
pub mod format;
pub mod init;
pub mod play;
pub mod rehearsal;

use std::process::ExitCode;

use anyhow::Result;

use crate::cli::args::{CliArgs, Command};

pub fn dispatch(args: &CliArgs) -> Result<ExitCode> {
    match args.command {
        Command::Init => init::run(args),
        Command::Check => check::run(args),
        Command::Play => play::run(args),
        Command::Fmt => format::run(args),
        Command::Rehearsal => rehearsal::run(args),
        Command::Explain => explain::run(args),
        Command::None => Ok(ExitCode::from(2)),
    }
}
