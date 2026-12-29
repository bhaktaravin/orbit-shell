use std::env;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::parser::split_words;
use crate::style::Theme;

pub enum BuiltinResult {
    Continue { code: i32 },
    Exit,
    NotBuiltin,
}

pub fn handle_builtin(input: &str, theme: &Theme) -> BuiltinResult {
    let home = home_dir();
    let home = home.as_ref().and_then(|path| path.to_str());
    let Some(parts) = split_words(input, home) else {
        println!("{}", theme.warn("unclosed quote"));
        return BuiltinResult::Continue { code: 2 };
    };

    if parts.is_empty() {
        return BuiltinResult::Continue { code: 0 };
    }

    match parts[0].as_str() {
        "exit" | "dock" => BuiltinResult::Exit,

        "cd" => {
            let code = match change_directory(&parts[1..]) {
                Ok(()) => 0,
                Err(error) => {
                    println!("{}", theme.warn(&format!("cd: {error}")));
                    1
                }
            };
            BuiltinResult::Continue { code }
        }

        "help" => {
            print_help(theme);
            BuiltinResult::Continue { code: 0 }
        }

        "clear" | "cls" => {
            if theme.color {
                print!("\x1b[2J\x1b[1;1H");
            } else {
                print!("\n\n\n\n\n");
            }
            BuiltinResult::Continue { code: 0 }
        }

        "flightlog" | "log" => {
            print_flightlog(theme);
            BuiltinResult::Continue { code: 0 }
        }

        // Flags, globs, variables and multiple paths go to the system `ls`.
        "ls" if needs_system_ls(input, &parts[1..]) => BuiltinResult::NotBuiltin,

        "ls" => {
            let code = list_directory(parts.get(1).map(String::as_str), theme);
            BuiltinResult::Continue { code }
        }

        _ => BuiltinResult::NotBuiltin,
    }
}

fn needs_system_ls(input: &str, args: &[String]) -> bool {
    args.len() > 1
        || args.iter().any(|arg| arg.starts_with('-'))
        || input.contains(['*', '?', '[', '$', '`'])
}

fn change_directory(args: &[String]) -> Result<(), String> {
    let target = match args {
        [] => home_dir().ok_or("could not resolve home directory")?,
        [arg] if arg == "-" => env::var_os("OLDPWD")
            .map(std::path::PathBuf::from)
            .ok_or("no previous directory")?,
        [arg] => std::path::PathBuf::from(arg),
        _ => return Err("too many arguments (quote paths that contain spaces)".to_string()),
    };

    let previous = env::current_dir();
    env::set_current_dir(&target).map_err(|error| error.to_string())?;
    if let Ok(previous) = previous {
        env::set_var("OLDPWD", previous);
    }
    if args.first().is_some_and(|arg| arg == "-") {
        println!("{}", target.display());
    }
    Ok(())
}

pub fn should_record_flight(input: &str) -> bool {
    !matches!(
        input.split_whitespace().next(),
        Some("help" | "clear" | "cls" | "flightlog" | "log")
    )
}

pub fn record_flight(command: &str, duration: Duration) {
    let path = crate::style::flightlog_path();
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    let millis = duration.as_millis();

    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{timestamp}\t{command}\t{millis}");
    }
}

fn print_help(theme: &Theme) {
    println!("{}", theme.nebula("Orbit Shell — built-in commands"));
    println!();
    println!(
        "  {}  change directory (no arg = home)",
        theme.accent("cd <dir>")
    );
    println!("  {}  list files", theme.accent("ls [dir]"));
    println!(
        "  {}  mission log of past commands",
        theme.accent("flightlog")
    );
    println!("  {}  clear the viewport", theme.accent("clear"));
    println!("  {}  undock and exit", theme.accent("exit / dock"));
    println!();
    println!("{}", theme.dim("Pipes are native: ls | grep orbit | wc -l"));
    println!(
        "{}",
        theme.dim("Prompt telemetry: ready · stable · debris field · <code>")
    );
    println!(
        "{}",
        theme.dim(
            "Use ↑/↓ for history · Tab to complete · Ctrl+R to search · → accepts comet trails"
        )
    );
}

fn print_flightlog(theme: &Theme) {
    let path = crate::style::flightlog_path();
    let contents = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(_) => {
            println!(
                "{}",
                theme.dim("no flight data yet — launch a command first")
            );
            return;
        }
    };

    let entries: Vec<_> = contents
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();

    if entries.is_empty() {
        println!(
            "{}",
            theme.dim("no flight data yet — launch a command first")
        );
        return;
    }

    println!("{}", theme.nebula("Mission log"));
    println!("{}", theme.dim("────────────────────────────────────────"));

    let start = entries.len().saturating_sub(20);
    for (offset, line) in entries[start..].iter().enumerate() {
        let mission = start + offset + 1;
        let fields: Vec<&str> = line.split('\t').collect();
        match fields.as_slice() {
            [timestamp, command, duration] => {
                let when = format_elapsed(timestamp);
                let elapsed = format_duration(duration);
                println!(
                    "{} {} {} {}",
                    theme.plasma(&format!("#{mission:03}")),
                    theme.dim(&when),
                    theme.accent(&elapsed),
                    command
                );
            }
            [timestamp, command] => {
                let when = format_elapsed(timestamp);
                println!(
                    "{} {} {}",
                    theme.plasma(&format!("#{mission:03}")),
                    theme.dim(&when),
                    command
                );
            }
            _ => println!("{} {}", theme.plasma(&format!("#{mission:03}")), line),
        }
    }
}

fn list_directory(path: Option<&str>, theme: &Theme) -> i32 {
    let target = path.map(Path::new).unwrap_or_else(|| Path::new("."));
    let entries = match fs::read_dir(target) {
        Ok(entries) => entries,
        Err(error) => {
            println!("{}", theme.warn(&format!("ls: {error}")));
            return 1;
        }
    };

    let mut names: Vec<String> = entries
        .filter_map(|entry| entry.ok())
        .map(|entry| {
            let name = entry.file_name().to_string_lossy().to_string();
            if entry.path().is_dir() {
                theme.plasma(&format!("{name}/"))
            } else {
                name
            }
        })
        .collect();

    names.sort_by_key(|name| name.to_lowercase());

    for name in names {
        println!("{name}");
    }

    0
}

fn format_duration(duration: &str) -> String {
    let Ok(millis) = duration.parse::<u64>() else {
        return "—".to_string();
    };

    if millis < 1_000 {
        format!("{millis}ms")
    } else {
        format!("{:.1}s", millis as f64 / 1_000.0)
    }
}

fn format_elapsed(timestamp: &str) -> String {
    let Ok(secs) = timestamp.parse::<u64>() else {
        return "unknown".to_string();
    };

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(secs);

    let delta = now.saturating_sub(secs);
    if delta < 60 {
        format!("{delta}s ago")
    } else if delta < 3600 {
        format!("{}m ago", delta / 60)
    } else if delta < 86_400 {
        format!("{}h ago", delta / 3600)
    } else {
        format!("{}d ago", delta / 86_400)
    }
}

fn home_dir() -> Option<std::path::PathBuf> {
    env::var_os("HOME").map(std::path::PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::needs_system_ls;
    use crate::parser::split_words;

    #[test]
    fn defers_complex_ls_to_system() {
        let defers = |input| needs_system_ls(input, &split_words(input, None).unwrap()[1..]);
        assert!(!defers("ls"));
        assert!(!defers("ls src"));
        assert!(!defers("ls \"my dir\""));
        assert!(defers("ls -la"));
        assert!(defers("ls *.rs"));
        assert!(defers("ls $HOME"));
        assert!(defers("ls src docs"));
    }
}
