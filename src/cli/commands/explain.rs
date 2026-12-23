// `baton explain`: write SYNTAX.md describing every registered keyword.
use std::process::ExitCode;

use anyhow::Result;

use crate::cli::args::CliArgs;
use crate::score::lexicon::explain::write_syntax;

pub fn run(args: &CliArgs) -> Result<ExitCode> {
    let rendered = write_syntax(args.fmt_to)?;
    println!("explain: {rendered}");
    Ok(ExitCode::SUCCESS)
}
