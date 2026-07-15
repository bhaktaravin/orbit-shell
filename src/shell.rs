use std::env;
use std::io;
use std::path::Path;
use std::time::Instant;

use rustyline::config::{CompletionType, Config};
use rustyline::error::ReadlineError;
use rustyline::Editor;

use crate::builtins::{handle_builtin, record_flight, should_record_flight, BuiltinResult};
use crate::completion::OrbitHelper;
use crate::config::OrbitConfig;
use crate::parser::{parse_pipeline, should_run_builtin};
use crate::pipe::run_pipeline;
use crate::style::{self, OrbitStatus, Theme};

pub fn run() -> io::Result<()> {
    let theme = Theme::from_env();
    let mut orbit_config = OrbitConfig::load();

    style::print_banner(&theme);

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

        // Handle alias/unalias builtins before expansion
        if let Some(result) = handle_alias_builtin(input, &mut orbit_config, &theme) {
            status.record(result);
            continue;
        }

        // Expand aliases
        let expanded = orbit_config.expand_alias(input);
        let expanded = expanded.trim();

        let started = Instant::now();
        let stages = parse_pipeline(expanded);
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

fn handle_alias_builtin(input: &str, config: &mut OrbitConfig, theme: &Theme) -> Option<i32> {
    let parts: Vec<&str> = input.splitn(3, char::is_whitespace).collect();

    match parts.first().copied() {
        Some("alias") => {
            if parts.len() < 2 {
                // List all aliases
                let mut keys: Vec<&String> = config.aliases.keys().collect();
                keys.sort();
                for key in keys {
                    let value = &config.aliases[key];
                    println!("{}={}", theme.accent(key), theme.dim(&format!("'{value}'")));
                }
                return Some(0);
            }

            let rest = input.strip_prefix("alias").unwrap().trim();
            if let Some((name, value)) = rest.split_once('=') {
                let name = name.trim().to_string();
                let value = value.trim();
                let value = if (value.starts_with('"') && value.ends_with('"'))
                    || (value.starts_with('\'') && value.ends_with('\''))
                {
                    value[1..value.len() - 1].to_string()
                } else {
                    value.to_string()
                };
                config.add_alias(name.clone(), value.clone());
                config.save_aliases();
                println!("{}", theme.dim(&format!("alias {name} → {value}")));
            } else {
                // Show single alias
                let name = rest.trim();
                if let Some(value) = config.aliases.get(name) {
                    println!("{}={}", theme.accent(name), theme.dim(&format!("'{value}'")));
                } else {
                    println!("{}", theme.warn(&format!("alias: {name} not defined")));
                }
            }
            Some(0)
        }

        Some("unalias") => {
            if parts.len() < 2 {
                println!("{}", theme.warn("unalias: missing alias name"));
                return Some(1);
            }
            let name = parts[1];
            if config.remove_alias(name) {
                config.save_aliases();
                println!("{}", theme.dim(&format!("removed alias: {name}")));
            } else {
                println!("{}", theme.warn(&format!("unalias: {name} not defined")));
            }
            Some(0)
        }

        _ => None,
    }
}
