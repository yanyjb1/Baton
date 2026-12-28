// Entry point: delegate to the cli and wrap the outcome as a process exit code.
mod cli;
mod machine;
mod protocol;
mod score;

use std::process::ExitCode;

fn main() -> ExitCode {
    match cli::dispatch::run() {
        Ok(code) => code,
        Err(err) => {
            eprintln!("baton error: {err:#}");
            ExitCode::FAILURE
        }
    }
}
