mod engine;
mod exec;
mod score;
mod state;

use std::env;
use std::fs;
use std::path::Path;
use std::process::ExitCode;

use anyhow::{bail, Context, Result};
use score::schema::Score;

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(err) => {
            eprintln!("baton error: {err:#}");
            ExitCode::FAILURE
        }
    }
}

fn parse_cli(args: &[String]) -> Result<(String, String, Vec<String>)> {
    if args.len() < 3 {
        bail!("usage:\n  baton check <file.score.yml> [--enable <plugin>]...\n  baton play <file.score.yml> [--enable <plugin>]...\n  baton fmt <file.score.yml>");
    }
    let cmd = args[1].clone();
    let path = args[2].clone();
    let mut enabled = Vec::new();
    let mut i = 3;
    while i < args.len() {
        match args[i].as_str() {
            "--enable" => {
                let Some(val) = args.get(i + 1) else {
                    bail!("`--enable` requires a plugin name");
                };
                for part in val.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    enabled.push(part.to_string());
                }
                i += 2;
            }
            other => bail!("unknown argument `{other}`"),
        }
    }
    Ok((cmd, path, enabled))
}

fn run() -> Result<ExitCode> {
    let args: Vec<String> = env::args().collect();
    let (cmd, path, enabled) = match parse_cli(&args) {
        Ok(parsed) => parsed,
        Err(err) => {
            eprintln!("{err}");
            return Ok(ExitCode::from(2));
        }
    };

    let text = fs::read_to_string(&path).with_context(|| format!("reading `{path}`"))?;
    if cmd == "fmt" {
        let formatted = score::fmt::format_score_yaml(&text);
        if formatted == text {
            println!("fmt (unchanged): {path}");
        } else {
            fs::write(&path, formatted).with_context(|| format!("writing `{path}`"))?;
            println!("fmt: {path}");
        }
        return Ok(ExitCode::SUCCESS);
    }

    let mut score = Score::from_yaml_str(&text).with_context(|| format!("parsing `{path}`"))?;
    if !enabled.is_empty() {
        score::plugin::apply_plugins(&mut score, Path::new(&path), &enabled)?;
    }

    match cmd.as_str() {
        "check" => {
            let errors = score::check::check_score(&score);
            if errors.is_empty() {
                println!("ok: {path}");
                Ok(ExitCode::SUCCESS)
            } else {
                for err in &errors {
                    eprintln!("error: {err}");
                }
                Ok(ExitCode::FAILURE)
            }
        }
        "play" => {
            let errors = score::check::check_score(&score);
            if !errors.is_empty() {
                for err in &errors {
                    eprintln!("error: {err}");
                }
                return Ok(ExitCode::FAILURE);
            }
            engine::runtime::run_stdio(&score)?;
            Ok(ExitCode::SUCCESS)
        }
        other => {
            eprintln!("unknown subcommand `{other}` (expected `check`, `play`, or `fmt`)");
            Ok(ExitCode::from(2))
        }
    }
}
