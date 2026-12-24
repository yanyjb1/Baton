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

const USAGE: &str = "usage:\n  baton init <file.orch.yml|file.orchestrator.yml> [--force]\n  baton check <file.score.yml> [--enable <plugin>]... [--types]\n  baton play <file.score.yml> [--enable <plugin>]...\n  baton fmt <file.score.yml> [--to zh|en|score]\n  baton rehearsal <file.score.yml> [--enable <plugin>]... [--orch file.orch.yml] [--roles N] [--rounds N] [--seed N] [--max-steps N] [--param k=v]... [--script file.jsonl] [--verbose]\n  baton explain [--zh|--en|--score]";

pub fn parse(argv: &[String]) -> Result<CliArgs> {
    let Some(sub) = argv.get(1) else {
        bail!("{USAGE}");
    };
    let command = match sub.as_str() {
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
        (String::new(), 2)
    } else {
        let Some(p) = argv.get(2) else {
            bail!("`baton {sub}` requires a score path");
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
        let flag = argv[i].as_str();
        let next = || argv.get(i + 1).map(String::as_str);
        match flag {
            "--enable" => {
                let Some(val) = next() else {
                    bail!("`--enable` requires a plugin name");
                };
                args.enabled.extend(
                    val.split(',')
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(String::from),
                );
                i += 2;
            }
            "--roles" | "--rounds" | "--seed" | "--max-steps" => {
                let val = next().with_context(|| format!("`{flag}` requires a number"))?;
                let n: u64 = val
                    .parse()
                    .with_context(|| format!("invalid `{flag}` value"))?;
                match flag {
                    "--roles" => args.roles = n as usize,
                    "--rounds" => args.rounds = n as usize,
                    "--seed" => args.seed = n,
                    _ => args.max_steps = Some(n as usize),
                }
                i += 2;
            }
            "--param" => {
                let val = next().context("`--param` requires `k=v`")?;
                let (k, v) = val.split_once('=').context("`--param` expects `k=v`")?;
                args.params
                    .insert(k.trim().to_string(), parse_param_val(v.trim()));
                i += 2;
            }
            "--script" | "--orch" => {
                let val = next().with_context(|| format!("`{flag}` requires a value"))?;
                match flag {
                    "--script" => args.script_path = Some(val.to_string()),
                    _ => args.orch_path = Some(val.to_string()),
                }
                i += 2;
            }
            "--to" => {
                let val = next().context("`--to` requires `zh`, `en`, or `score`")?;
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
    } else if raw == "true" || raw == "false" {
        json!(raw == "true")
    } else {
        json!(raw)
    }
}
