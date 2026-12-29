use std::env;
use std::io::{self, IsTerminal};
use std::path::Path;
use std::time::Instant;

use rustyline::config::{CompletionType, Config};
use rustyline::error::ReadlineError;
use rustyline::Editor;

use crate::builtins::{handle_builtin, record_flight, should_record_flight, BuiltinResult};
use crate::completion::OrbitHelper;
use crate::parser::{parse_pipeline, should_run_builtin};
use crate::pipe::run_pipeline;
use crate::style::{self, OrbitStatus, Theme};

pub fn run() -> io::Result<()> {
    let theme = Theme::from_env();
    style::print_banner(&theme);

    // Ctrl+C should stop the running command, not the shell. A handler, unlike
    // ignoring the signal, is reset in child processes, so they still stop.
    // Scripted input keeps the default so Ctrl+C ends the whole run.
    if io::stdin().is_terminal() {
        ctrlc::set_handler(|| {}).map_err(|error| io::Error::other(error.to_string()))?;
    }

    let config = Config::builder()
        .completion_type(CompletionType::List)
        .build();

    let mut editor = Editor::with_config(config).map_err(|error| {
        io::Error::new(io::ErrorKind::Other, error.to_string())
    })?;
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
                return Err(io::Error::new(io::ErrorKind::Other, error.to_string()));
            }
        };

        let input = input.trim();
        if input.is_empty() {
            continue;
        }

        let _ = editor.add_history_entry(input);
        let _ = editor.save_history(&history_path);

        let started = Instant::now();
        let stages = parse_pipeline(input);
        if stages.is_empty() {
            continue;
        }

        if stages.len() == 1 && should_run_builtin(&stages[0]) {
            match handle_builtin(&stages[0], &theme) {
                BuiltinResult::Exit => break,
                BuiltinResult::Continue { code } => {
                    if should_record_flight(input) {
                        record_flight(input, started.elapsed());
                    }
                    status.record(code);
                    continue;
                }
                BuiltinResult::NotBuiltin => {}
            }
        }

        style::print_trajectory(&theme, &stages);

        let code = match run_pipeline(&stages) {
            Ok(code) => code,
            Err(error) => {
                println!("{}", theme.warn(&format!("trajectory failed: {error}")));
                1
            }
        };

        if should_record_flight(input) {
            record_flight(input, started.elapsed());
        }
        status.record(code);
    }

    Ok(())
}
