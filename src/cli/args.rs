use anyhow::{bail, Context, Result};

use serde_json::{json, Value};

use crate::score::syntax::lexicon::Style;

#[derive(Debug, Default)]
pub struct CliArgs {
    pub command: Command,
    pub path: String,
    pub enabled: Vec<String>,
    pub fmt_to: Option<Style>,
    pub show_types: bool,
    pub force: bool,
    pub roles: usize,
    pub rounds: usize,
    pub seed: u64,
    pub max_steps: Option<usize>,
    pub params: std::collections::BTreeMap<String, Value>,
    pub script_path: Option<String>,
    pub orch_path: Option<String>,
    pub verbose: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub enum Command {
    Init,
    Check,
    Play,
    Fmt,
    Rehearsal,
    Explain,
    #[default]
    None,
}

pub fn parse(argv: &[String]) -> Result<CliArgs> {
    if argv.len() < 2 {
        bail!(
            "usage:\n  baton init <file.orch.yml|file.orchestrator.yml> [--force]\n  baton check <file.score.yml> [--enable <plugin>]... [--types]\n  baton play <file.score.yml> [--enable <plugin>]...\n  baton fmt <file.score.yml> [--to zh|en|score]\n  baton rehearsal <file.score.yml> [--enable <plugin>]... [--orch file.orch.yml] [--roles N] [--rounds N] [--seed N] [--max-steps N] [--param k=v]... [--script file.jsonl] [--verbose]\n  baton explain [--zh|--en|--score]"
        );
    }
    let command = match argv[1].as_str() {
        "init" => Command::Init,
        "check" => Command::Check,
        "play" => Command::Play,
        "fmt" => Command::Fmt,
        "rehearsal" => Command::Rehearsal,
        "explain" => Command::Explain,
        other => bail!(
            "unknown subcommand `{other}` (expected `init`, `check`, `play`, `fmt`, `rehearsal`, or `explain`)"
        ),
    };
    // `explain` writes to the cwd and takes no score path; every other command needs one.
    let (path, mut i) = if command == Command::Explain {
        if argv.len() < 2 {
            bail!("usage: baton explain [--zh|--en|--score]");
        }
        (String::new(), 2)
    } else {
        let Some(p) = argv.get(2) else {
            bail!("`baton {0}` requires a score path", argv[1]);
        };
        (p.clone(), 3)
    };
    let mut args = CliArgs {
        command,
        path,
        roles: 6,
        rounds: 2,
        seed: 42,
        ..Default::default()
    };
    while i < argv.len() {
        match argv[i].as_str() {
            "--enable" => {
                let Some(val) = argv.get(i + 1) else {
                    bail!("`--enable` requires a plugin name");
                };
                for part in val.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    args.enabled.push(part.to_string());
                }
                i += 2;
            }
            "--roles" => {
                let val = argv.get(i + 1).context("`--roles` requires a number")?;
                args.roles = val.parse().context("invalid `--roles` value")?;
                i += 2;
            }
            "--rounds" => {
                let val = argv.get(i + 1).context("`--rounds` requires a number")?;
                args.rounds = val.parse().context("invalid `--rounds` value")?;
                i += 2;
            }
            "--seed" => {
                let val = argv.get(i + 1).context("`--seed` requires a number")?;
                args.seed = val.parse().context("invalid `--seed` value")?;
                i += 2;
            }
            "--max-steps" => {
                let val = argv.get(i + 1).context("`--max-steps` requires a number")?;
                args.max_steps = Some(val.parse().context("invalid `--max-steps` value")?);
                i += 2;
            }
            "--param" => {
                let val = argv.get(i + 1).context("`--param` requires `k=v`")?;
                let (k, v) = val.split_once('=').context("`--param` expects `k=v`")?;
                args.params
                    .insert(k.trim().to_string(), parse_param_val(v.trim()));
                i += 2;
            }
            "--script" => {
                let val = argv.get(i + 1).context("`--script` requires a file path")?;
                args.script_path = Some(val.clone());
                i += 2;
            }
            "--orch" => {
                let val = argv.get(i + 1).context("`--orch` requires a file path")?;
                args.orch_path = Some(val.clone());
                i += 2;
            }
            "--to" => {
                let val = argv
                    .get(i + 1)
                    .context("`--to` requires `zh`, `en`, or `score`")?;
                args.fmt_to = Some(Style::parse(val).with_context(|| {
                    format!("invalid `--to` value `{val}` (expected zh|en|score)")
                })?);
                i += 2;
            }
            "--zh" => {
                args.fmt_to = Some(Style::Zh);
                i += 1;
            }
            "--en" => {
                args.fmt_to = Some(Style::En);
                i += 1;
            }
            "--score" => {
                args.fmt_to = Some(Style::Score);
                i += 1;
            }
            "--verbose" => {
                args.verbose = true;
                i += 1;
            }
            "--types" => {
                args.show_types = true;
                i += 1;
            }
            "--force" => {
                args.force = true;
                i += 1;
            }
            other => bail!("unknown argument `{other}`"),
        }
    }
    Ok(args)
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
