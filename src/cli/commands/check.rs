// `baton check`: load a score, validate, report errors.
use std::process::ExitCode;

use anyhow::Result;

use crate::cli::args::CliArgs;
use crate::score::check::check_score;
use crate::score::loading::loader::load_score;
use crate::score::types::typecheck_score;

pub fn run(args: &CliArgs) -> Result<ExitCode> {
    let score = load_score(&args.path, &args.enabled)?;
    let errors = check_score(&score);
    if args.show_types {
        let report = typecheck_score(&score);
        println!("types:\n{}", report.format_types());
    }
    if errors.is_empty() {
        println!("ok: {}", args.path);
        Ok(ExitCode::SUCCESS)
    } else {
        for err in &errors {
            eprintln!("error: {err}");
        }
        Ok(ExitCode::FAILURE)
    }
}
