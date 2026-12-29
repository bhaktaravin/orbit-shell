use std::env;
use std::io::{self, IsTerminal};
use std::path::Path;
use std::time::Instant;

use rustyline::config::{CompletionType, Config};
use rustyline::error::ReadlineError;
use rustyline::Editor;

use crate::builtins::{record_flight, should_record_flight};
use crate::completion::OrbitHelper;
use crate::parser::{parse, ParseError};
use crate::pipe::{run_in_system_shell, run_steps, Outcome};
use crate::style::{self, OrbitStatus, Theme};

pub fn run() -> io::Result<i32> {
    let theme = Theme::from_env();
    style::print_banner(&theme);

    // Ctrl+C should stop the running command, not the shell. A handler, unlike
    // ignoring the signal, is reset in child processes, so they still stop.
    // Scripted input keeps the default so Ctrl+C ends the whole run.
    if io::stdin().is_terminal() {
        ctrlc::set_handler(|| {}).map_err(|error| io::Error::other(error.to_string()))?;
    }

    if let Ok(cwd) = env::current_dir() {
        env::set_var("PWD", cwd);
    }

    let config = Config::builder()
        .completion_type(CompletionType::List)
        .build();

    let mut editor =
        Editor::with_config(config).map_err(|error| io::Error::other(error.to_string()))?;
    editor.set_helper(Some(OrbitHelper::new(&theme)));

    let history_path = style::history_path();
    let _ = editor.load_history(&history_path);

    let mut status = OrbitStatus::default();

    loop {
        let cwd = env::current_dir().unwrap_or_else(|_| Path::new(".").to_path_buf());
        let prompt = style::orbit_prompt(&theme, &cwd, &status);

        let input = match editor.readline(&prompt) {
            Ok(line) => line,
            Err(ReadlineError::Interrupted) => {
                println!();
                continue;
            }
            Err(ReadlineError::Eof) => break,
            Err(error) => {
                return Err(io::Error::other(error.to_string()));
            }
        };

        let input = input.trim();
        if input.is_empty() {
            continue;
        }

        let _ = editor.add_history_entry(input);
        let _ = editor.save_history(&history_path);

        let started = Instant::now();
        let outcome = match parse(input) {
            Ok(steps) if steps.is_empty() => continue,
            Ok(steps) => run_steps(&steps, status.code(), &theme),
            Err(ParseError::NeedsSh) => Outcome::Finished(run_in_system_shell(input)),
            Err(ParseError::Syntax(message)) => {
                eprintln!("{}", theme.warn(&message));
                Outcome::Finished(2)
            }
        };

        let code = match outcome {
            Outcome::Exit(code) => return Ok(code),
            Outcome::Finished(code) => code,
        };
        if should_record_flight(input) {
            record_flight(input, started.elapsed());
        }
        status.record(code);
    }

    Ok(0)
}
