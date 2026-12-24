// `baton check`: load a score, validate structure and types, optionally print inferred types.
use std::process::ExitCode;

use anyhow::Result;

use crate::cli::args::CliArgs;
use crate::score::check::structural::check_score_full;
use crate::score::loading::loader::load_score;

pub fn run(args: &CliArgs) -> Result<ExitCode> {
    let score = load_score(&args.path, &args.enabled)?;
    let (errors, report) = check_score_full(&score);
    if args.show_types {
        println!("types:\n{}", report.format_types());
    }
    if !errors.is_empty() {
        for err in &errors {
            eprintln!("error: {err}");
        }
        return Ok(ExitCode::FAILURE);
    }
    println!("ok: {}", args.path);
    Ok(ExitCode::SUCCESS)
}
