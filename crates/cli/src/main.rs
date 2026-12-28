//! `skulltape-cli`: the operations of Skulltape as commands, and with `mcp` as tools for AI agents.
//! It only passes requests on; the app does and checks everything. See docs/AGENTS-INTERFACE.md.
mod app;
mod human;
mod mcp;
mod options;

use options::Wanted;
use serde_json::{json, Value};
use skulltape_control::{ask, from_base64, ops, Code, Done, Failure, Op, Trouble};
use std::{
    io::{IsTerminal, Write},
    path::PathBuf,
    process::ExitCode,
};

/// Scripts rely on these. Success is 0.
const REFUSED: u8 = 1;
const WRONG_USE: u8 = 2;
const NOT_REACHED: u8 = 3;
const SWITCHED_OFF: u8 = 4;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    match args.first().map(String::as_str) {
        Some("mcp") => {
            mcp::serve();
            return ExitCode::SUCCESS;
        }
        // Only for `app::reach`.
        Some("start-app") => return ExitCode::from(app::start().is_err() as u8),
        Some("--version" | "-V") => {
            say(&format!("skulltape-cli {}", env!("CARGO_PKG_VERSION")));
            return ExitCode::SUCCESS;
        }
        _ => {}
    }
    match options::parse(&args) {
        Ok(Wanted::Help(text)) => {
            say(&text);
            ExitCode::SUCCESS
        }
        Ok(Wanted::Run {
            op,
            request,
            json,
            out,
        }) => match run(op, &request, out) {
            Ok(data) => {
                say(&if json {
                    data.to_string()
                } else {
                    human::text(&data)
                });
                ExitCode::SUCCESS
            }
            Err((code, message)) => {
                if json {
                    say(&json!({"error": message}).to_string());
                } else {
                    eprintln!("{}", options::in_cli_words(&message));
                }
                ExitCode::from(code)
            }
        },
        Err(message) => {
            eprintln!("{message}");
            ExitCode::from(WRONG_USE)
        }
    }
}

/// `println!` panics when the reader has gone, as with `| head`.
fn say(text: &str) {
    let _ = writeln!(std::io::stdout(), "{text}");
}

fn run(
    op: &Op,
    request: &skulltape_control::Request,
    out: Option<PathBuf>,
) -> Result<Value, (u8, String)> {
    let pipe = app::reach().map_err(|message| (NOT_REACHED, message))?;
    let bar = std::io::stderr().is_terminal();
    let answer = ask(pipe, request, &mut |done| {
        if bar {
            eprint!("\r{:3.0} %", done * 100.0);
        }
        true
    });
    if bar {
        eprint!("\r     \r");
    }
    match answer {
        Ok(Done { mut data, image }) => {
            if let Some(image) = image {
                let bytes = from_base64(&image.base64)
                    .ok_or((REFUSED, "The picture arrived damaged.".into()))?;
                let file = out.unwrap_or_else(|| picture_name(op, &data));
                std::fs::write(&file, bytes).map_err(|e| {
                    (
                        REFUSED,
                        format!("{} could not be written: {e}", file.display()),
                    )
                })?;
                data["saved"] = json!(std::path::absolute(&file).unwrap_or(file));
            }
            Ok(data)
        }
        Err(Trouble::App(Failure { code, message })) => Err((
            match code {
                Code::Off => SWITCHED_OFF,
                Code::BadRequest => WRONG_USE,
                Code::Refused => REFUSED,
            },
            message,
        )),
        Err(Trouble::Lost | Trouble::Stopped) => Err((NOT_REACHED, app::LOST.into())),
    }
}

/// In the current folder: `2026-12-23_19-05-12_mirage_r14 6.02s.jpg`
fn picture_name(op: &Op, data: &Value) -> PathBuf {
    let id = data["id"]
        .as_str()
        .unwrap_or(op.cli)
        .replace(['/', '\\', ':'], "_");
    format!("{id} {}s.jpg", data["at"]).into()
}

/// The operation with this command or tool name.
fn find(name: &str) -> Option<&'static Op> {
    ops::OPS.iter().find(|op| op.cli == name || op.name == name)
}
