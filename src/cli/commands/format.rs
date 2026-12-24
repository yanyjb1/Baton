// `baton fmt`: convert built-in keywords and reorder layers via `serde_yaml::Value`, writing back in place.
use std::fs;
use std::process::ExitCode;

use anyhow::{Context, Result};

use crate::cli::args::CliArgs;
use crate::score::tools::format::format_score;

pub fn run(args: &CliArgs) -> Result<ExitCode> {
    let text =
        fs::read_to_string(&args.path).with_context(|| format!("reading `{}`", args.path))?;
    let formatted =
        format_score(&text, args.fmt_to).with_context(|| format!("formatting `{}`", args.path))?;
    if formatted == text {
        println!("fmt (unchanged): {}", args.path);
    } else {
        fs::write(&args.path, formatted).with_context(|| format!("writing `{}`", args.path))?;
        println!("fmt: {}", args.path);
    }
    Ok(ExitCode::SUCCESS)
}
