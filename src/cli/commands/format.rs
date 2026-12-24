// `baton fmt`: convert built-in keywords and reorder layers, writing back in place.
use std::fs;
use std::process::ExitCode;

use anyhow::{Context, Result};

use crate::cli::args::CliArgs;
use crate::score::tools::convert::convert_keywords;
use crate::score::tools::format::format_score_yaml;

pub fn run(args: &CliArgs) -> Result<ExitCode> {
    let text =
        fs::read_to_string(&args.path).with_context(|| format!("reading `{}`", args.path))?;
    let converted = match args.fmt_to {
        Some(style) => convert_keywords(&text, style),
        None => text.clone(),
    };
    let formatted = format_score_yaml(&converted);
    if formatted == text {
        println!("fmt (unchanged): {}", args.path);
    } else {
        fs::write(&args.path, formatted).with_context(|| format!("writing `{}`", args.path))?;
        println!("fmt: {}", args.path);
    }
    Ok(ExitCode::SUCCESS)
}
