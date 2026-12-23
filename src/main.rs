mod engine;
mod exec;
mod score;
mod state;

use std::env;
use std::fs;
use std::path::Path;
use std::process::ExitCode;

use anyhow::{bail, Context, Result};
use engine::rehearsal::RehearsalOpts;
use score::schema::Score;
use serde_json::{json, Value};
use std::collections::BTreeMap;

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(err) => {
            eprintln!("baton error: {err:#}");
            ExitCode::FAILURE
        }
    }
}

struct CliArgs {
    cmd: String,
    path: String,
    enabled: Vec<String>,
    fmt_to: Option<score::convert::Style>,
    rehearsal: RehearsalOpts,
}

fn parse_cli(args: &[String]) -> Result<CliArgs> {
    if args.len() < 3 {
        bail!(
            "usage:\n  baton check <file.score.yml> [--enable <plugin>]...\n  baton play <file.score.yml> [--enable <plugin>]...\n  baton fmt <file.score.yml> [--to zh|en|score]\n  baton rehearsal <file.score.yml> [--enable <plugin>]... [--roles N] [--rounds N] [--seed N] [--param k=v]... [--script file.jsonl] [--verbose]"
        );
    }
    let cmd = args[1].clone();
    let path = args[2].clone();
    let mut enabled = Vec::new();
    let mut fmt_to = None;
    let mut rehearsal = RehearsalOpts {
        roles: 6,
        rounds: 2,
        seed: 42,
        params: BTreeMap::new(),
        script_path: None,
        verbose: false,
    };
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
            "--roles" => {
                let val = args.get(i + 1).context("`--roles` requires a number")?;
                rehearsal.roles = val.parse().context("invalid `--roles` value")?;
                i += 2;
            }
            "--rounds" => {
                let val = args.get(i + 1).context("`--rounds` requires a number")?;
                rehearsal.rounds = val.parse().context("invalid `--rounds` value")?;
                i += 2;
            }
            "--seed" => {
                let val = args.get(i + 1).context("`--seed` requires a number")?;
                rehearsal.seed = val.parse().context("invalid `--seed` value")?;
                i += 2;
            }
            "--param" => {
                let val = args.get(i + 1).context("`--param` requires `k=v`")?;
                let (k, v) = val.split_once('=').context("`--param` expects `k=v`")?;
                rehearsal.params.insert(k.trim().to_string(), parse_param_val(v.trim()));
                i += 2;
            }
            "--script" => {
                let val = args.get(i + 1).context("`--script` requires a file path")?;
                rehearsal.script_path = Some(val.clone());
                i += 2;
            }
            "--to" => {
                let val = args.get(i + 1).context("`--to` requires `zh`, `en`, or `score`")?;
                fmt_to = Some(
                    score::convert::Style::parse(val)
                        .with_context(|| format!("invalid `--to` value `{val}` (expected zh|en|score)"))?,
                );
                i += 2;
            }
            "--verbose" => {
                rehearsal.verbose = true;
                i += 1;
            }
            other => bail!("unknown argument `{other}`"),
        }
    }
    Ok(CliArgs {
        cmd,
        path,
        enabled,
        fmt_to,
        rehearsal,
    })
}

fn parse_param_val(raw: &str) -> Value {
    if let Ok(i) = raw.parse::<i64>() {
        json!(i)
    } else if let Ok(f) = raw.parse::<f64>() {
        json!(f)
    } else if raw == "true" {
        json!(true)
    } else if raw == "false" {
        json!(false)
    } else {
        json!(raw)
    }
}

fn run() -> Result<ExitCode> {
    let args: Vec<String> = env::args().collect();
    let cli = match parse_cli(&args) {
        Ok(parsed) => parsed,
        Err(err) => {
            eprintln!("{err}");
            return Ok(ExitCode::from(2));
        }
    };

    let text = fs::read_to_string(&cli.path).with_context(|| format!("reading `{}`", cli.path))?;
    if cli.cmd == "fmt" {
        let converted = match cli.fmt_to {
            Some(style) => score::convert::convert_keywords(&text, style),
            None => text.clone(),
        };
        let formatted = score::fmt::format_score_yaml(&converted);
        if formatted == text {
            println!("fmt (unchanged): {}", cli.path);
        } else {
            fs::write(&cli.path, formatted).with_context(|| format!("writing `{}`", cli.path))?;
            println!("fmt: {}", cli.path);
        }
        return Ok(ExitCode::SUCCESS);
    }

    let mut score = Score::from_yaml_str(&text).with_context(|| format!("parsing `{}`", cli.path))?;
    score::import::apply_imports(&mut score, Path::new(&cli.path))?;
    if !cli.enabled.is_empty() {
        score::plugin::apply_plugins(&mut score, Path::new(&cli.path), &cli.enabled)?;
    }

    match cli.cmd.as_str() {
        "check" => {
            let errors = score::check::check_score(&score);
            if errors.is_empty() {
                println!("ok: {}", cli.path);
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
        "rehearsal" => {
            let errors = score::check::check_score(&score);
            if !errors.is_empty() {
                for err in &errors {
                    eprintln!("error: {err}");
                }
                return Ok(ExitCode::FAILURE);
            }
            engine::rehearsal::run_rehearsal(&score, &cli.rehearsal)?;
            Ok(ExitCode::SUCCESS)
        }
        other => {
            eprintln!("unknown subcommand `{other}` (expected `check`, `play`, `fmt`, or `rehearsal`)");
            Ok(ExitCode::from(2))
        }
    }
}
