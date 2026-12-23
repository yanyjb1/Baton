// Entry point: delegate to the cli and wrap the outcome as a process exit code.
mod cli;
mod engine;
mod exec;
mod lang;
mod score;
mod state;

use std::process::ExitCode;

fn main() -> ExitCode {
    match cli::run() {
        Ok(code) => code,
        Err(err) => {
            eprintln!("baton error: {err:#}");
            ExitCode::FAILURE
        }
    }
}
