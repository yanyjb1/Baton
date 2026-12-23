// `baton rehearsal`: load, validate, then run the in-memory rehearsal driver.
use std::process::ExitCode;

use anyhow::Result;

use crate::cli::args::CliArgs;
use crate::engine::rehearsal::run_rehearsal;
use crate::score::check::check_score_full;
use crate::score::loading::loader::load_score;

pub fn run(args: &CliArgs) -> Result<ExitCode> {
    let score = load_score(&args.path, &args.enabled)?;
    let (errors, _) = check_score_full(&score);
    if !errors.is_empty() {
        for err in &errors {
            eprintln!("error: {err}");
        }
        return Ok(ExitCode::FAILURE);
    }
    run_rehearsal(&score, &args.rehearsal)?;
    Ok(ExitCode::SUCCESS)
}
