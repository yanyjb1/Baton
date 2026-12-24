// `baton rehearsal`: load, validate, then run the in-memory rehearsal driver with raw CLI options.
use std::process::ExitCode;

use anyhow::Result;

use crate::cli::args::CliArgs;
use crate::protocol::rehearsal::{run_rehearsal, RehearsalOpts};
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
    let opts = RehearsalOpts {
        roles: args.roles,
        rounds: args.rounds,
        seed: args.seed,
        max_steps: args.max_steps,
        params: args.params.clone(),
        script_path: args.script_path.clone(),
        orch_path: args.orch_path.clone(),
        verbose: args.verbose,
    };
    run_rehearsal(&score, &opts)?;
    Ok(ExitCode::SUCCESS)
}
