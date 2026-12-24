// `baton play`: load, validate, then drive the judge protocol.
use std::process::ExitCode;

use anyhow::Result;

use crate::cli::args::CliArgs;
use crate::protocol::stdio::run_stdio;
use crate::score::check::structural::check_score_full;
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
    run_stdio(&score)?;
    Ok(ExitCode::SUCCESS)
}
