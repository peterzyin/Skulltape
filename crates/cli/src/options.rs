//! The command line. Commands, options and help all come from the table of operations.
use crate::find;
use serde_json::{Map, Value};
use skulltape_control::{ops::OPS, Arg, Kind, Op, Request};
use std::path::PathBuf;

pub enum Wanted {
    Help(String),
    Run {
        op: &'static Op,
        request: Request,
        json: bool,
        /// Where a picture goes.
        out: Option<PathBuf>,
    },
}

pub fn parse(args: &[String]) -> Result<Wanted, String> {
    let mut args = args.iter().map(String::as_str).peekable();
    let (mut op, mut json, mut out) = (None, false, None);
    let mut given = Map::new();
    while let Some(word) = args.next() {
        match (word, op) {
            ("--json", _) => json = true,
            ("--help" | "-h", Some(op)) => return Ok(Wanted::Help(help_for(op))),
            ("help" | "--help" | "-h", None) => {
                return Ok(Wanted::Help(
                    args.next().and_then(find).map_or_else(help, help_for),
                ));
            }
            (name, None) => {
                op = Some(find(name).ok_or_else(|| {
                    format!("There is no command {name}. See: skulltape-cli help")
                })?);
            }
            (_, Some(op)) => {
                let Some(option) = word.strip_prefix("--") else {
                    // A list takes every word that is left.
                    let arg = positional(op)
                        .find(|a| !given.contains_key(a.name))
                        .or_else(|| positional(op).last().filter(|a| is_list(a)));
                    let arg =
                        arg.ok_or_else(|| format!("{word:?} is one too many. {}", usage(op)))?;
                    add(&mut given, arg, value(arg, word)?);
                    continue;
                };
                let (name, mut text) = match option.split_once('=') {
                    Some((name, text)) => (name, Some(text)),
                    None => (option, None),
                };
                if name == "out" && takes_picture(op) {
                    out = Some(
                        text.or_else(|| args.next())
                            .ok_or("--out needs a file name.")?
                            .into(),
                    );
                    continue;
                }
                let arg = op.args.iter().find(|a| a.name == name.replace('-', "_"));
                let arg =
                    arg.ok_or_else(|| format!("There is no option --{name}. {}", usage(op)))?;
                if text.is_none() {
                    // `--copy` alone means yes.
                    text = match arg.kind {
                        Kind::Flag => args.next_if(|next| truth(next).is_some()).or(Some("true")),
                        _ => args.next(),
                    };
                }
                let text = text.ok_or_else(|| format!("--{name} needs a value. {}", usage(op)))?;
                add(&mut given, arg, value(arg, text)?);
            }
        }
    }
    let Some(op) = op else {
        return Ok(Wanted::Help(help()));
    };
    if let Some(missing) = positional(op).find(|a| !given.contains_key(a.name)) {
        return Err(format!(
            "{} is missing. {}",
            missing.name.to_uppercase(),
            usage(op)
        ));
    }
    Ok(Wanted::Run {
        op,
        request: Request {
            op: op.name.into(),
            args: given,
        },
        json,
        out,
    })
}

/// The last one counts, except in a list, which grows.
fn add(given: &mut Map<String, Value>, arg: &Arg, value: Value) {
    if let (Some(Value::Array(all)), Value::Array(more)) = (given.get_mut(arg.name), &value) {
        all.extend(more.iter().cloned());
    } else {
        given.insert(arg.name.into(), value);
    }
}

fn is_list(arg: &Arg) -> bool {
    matches!(arg.kind, Kind::List(_))
}

fn value(arg: &Arg, text: &str) -> Result<Value, String> {
    let read = match arg.kind {
        Kind::Text | Kind::Pairs => Some(text.into()),
        Kind::Flag => truth(text).map(Value::from),
        Kind::Whole(..) => text.parse::<i64>().ok().map(Value::from),
        Kind::Seconds => text
            .parse::<f64>()
            .ok()
            .filter(|s| s.is_finite())
            .map(Value::from),
        Kind::List(_) => {
            let all = text.split(',').map(str::trim).filter(|s| !s.is_empty());
            Some(all.collect())
        }
    };
    let wants = match arg.kind {
        Kind::Text | Kind::Pairs | Kind::List(_) => "text",
        Kind::Flag => "on or off",
        Kind::Whole(..) => "a whole number",
        Kind::Seconds => "a number of seconds",
    };
    read.ok_or_else(|| {
        format!(
            "{} must be {wants}, not {text:?}.",
            arg.name.replace('_', "-")
        )
    })
}

fn truth(text: &str) -> Option<bool> {
    match text.to_ascii_lowercase().as_str() {
        "on" | "true" | "yes" => Some(true),
        "off" | "false" | "no" => Some(false),
        _ => None,
    }
}

/// What must be given needs no `--name`.
fn positional(op: &'static Op) -> impl Iterator<Item = &'static Arg> {
    op.args.iter().filter(|a| a.required)
}

fn takes_picture(op: &Op) -> bool {
    op.name == "clip_frame"
}

fn usage(op: &'static Op) -> String {
    let mut out = format!("Usage: skulltape-cli {}", op.cli);
    for arg in positional(op) {
        out += &format!(" {}", arg.name.to_uppercase());
        if is_list(arg) {
            out += "...";
        }
    }
    if op.args.iter().any(|a| !a.required) || takes_picture(op) {
        out += " [options]";
    }
    format!("{out}\nMore: skulltape-cli help {}", op.cli)
}

fn help() -> String {
    let mut out =
        String::from("Works with the clips of Skulltape, which must allow it: Settings > App.\n\n");
    for op in OPS {
        out += &format!("  skulltape-cli {:<14} {}\n", op.cli, op.title);
    }
    out + "  skulltape-cli mcp            Serves the same as tools for AI agents (MCP over stdio)\n\n\
           skulltape-cli help COMMAND says more. --json gives JSON.\n\
           Exit codes: 0 done, 1 refused, 2 wrong use, 3 Skulltape not reached, 4 not allowed in the settings."
}

fn help_for(op: &'static Op) -> String {
    let usage = usage(op);
    let mut out = format!(
        "{}\n\n{}\n",
        in_cli_words(op.what),
        usage.lines().next().unwrap_or_default()
    );
    for arg in op.args {
        let name = match (arg.required, arg.kind) {
            (true, _) => arg.name.to_uppercase(),
            (false, Kind::Flag) => format!("--{} [on|off]", arg.name.replace('_', "-")),
            (false, _) => format!("--{} ...", arg.name.replace('_', "-")),
        };
        out += &format!("  {name:<24} {}\n", in_cli_words(arg.what));
    }
    if takes_picture(op) {
        out += "  --out ...                File for the picture. Default: a new name in the current folder.\n";
    }
    out.trim_end().into()
}

/// The texts name MCP tools; here they are commands.
pub fn in_cli_words(text: &str) -> String {
    OPS.iter()
        .fold(text.to_owned(), |text, op| text.replace(op.name, op.cli))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn args(line: &str) -> Result<Value, String> {
        let words: Vec<String> = line.split(' ').map(Into::into).collect();
        match parse(&words)? {
            Wanted::Run { op, request, .. } => Ok(json!([op.name, request.args])),
            Wanted::Help(text) => Ok(text.into()),
        }
    }

    #[test]
    fn commands() {
        assert_eq!(
            args("trim latest --first-kill -2 --after=1.5"),
            Ok(json!(["trim_clip", {"clip": "latest", "first_kill": -2, "after": 1.5}]))
        );
        assert_eq!(
            args("export latest --copy --limit-mb 25"),
            Ok(json!(["export_clip", {"clip": "latest", "copy": true, "limit_mb": 25}]))
        );
        assert_eq!(
            args("tracks x --voice off --mic"),
            Ok(json!(["set_tracks", {"clip": "x", "voice": false, "mic": true}]))
        );
        assert_eq!(
            args("favourite x on"),
            Ok(json!(["set_favourite", {"clip": "x", "favourite": true}]))
        );
        assert_eq!(
            args("montage a b,c --name Best d"),
            Ok(json!(["make_montage", {"clips": ["a", "b", "c", "d"], "name": "Best"}]))
        );
        // The names of the tools work too.
        assert_eq!(args("list_clips --min_kills 3"), args("list --min-kills 3"));
    }

    #[test]
    fn mistakes() {
        for (line, says) in [
            ("dance", "no command dance"),
            ("get", "CLIP is missing"),
            ("get a b", "one too many"),
            ("montage", "Usage: skulltape-cli montage CLIPS... [options]"),
            ("get a --volume 3", "no option --volume"),
            ("list --limit", "needs a value"),
            ("list --limit many", "whole number"),
            ("trim latest --start inf", "number of seconds"),
            ("recording maybe", "on or off"),
        ] {
            let message = args(line).unwrap_err();
            assert!(message.contains(says), "{line}: {message}");
        }
    }

    #[test]
    fn help_covers_everything() {
        let all = help();
        for op in OPS {
            assert!(all.contains(op.cli));
            let text = args(&format!("help {}", op.cli)).unwrap().to_string();
            assert!(op
                .args
                .iter()
                .filter(|a| !a.required)
                .all(|a| text.contains(&a.name.replace('_', "-"))));
            assert!(!text.contains("_clip"), "{text}");
        }
    }
}
