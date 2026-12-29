use std::env;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::parser::is_name;
use crate::style::Theme;

pub const NAMES: &[&str] = &[
    "cd",
    "clear",
    "cls",
    "dock",
    "exit",
    "export",
    "flightlog",
    "help",
    "log",
    "ls",
    "unset",
];

pub enum BuiltinResult {
    Continue(i32),
    Exit(i32),
}

pub struct Context<'a> {
    pub theme: &'a Theme,
    pub last_code: i32,
    /// Output goes to the shell's own stdout, not to a pipe or file.
    pub to_screen: bool,
    /// Must not change the shell's directory, variables or lifetime.
    pub isolated: bool,
    pub out: &'a mut dyn Write,
    pub err: &'a mut dyn Write,
}

/// Whether a built-in runs this command. `ls` with flags, files or several
/// paths is left to the system `ls`.
pub fn handles(args: &[String], needs_sh: bool) -> bool {
    match args {
        [name, rest @ ..] if name == "ls" => match rest {
            [] => !needs_sh,
            [path] => {
                let is_file = Path::new(path).exists() && !Path::new(path).is_dir();
                !needs_sh && !path.starts_with('-') && !is_file
            }
            _ => false,
        },
        [name, ..] => NAMES.contains(&name.as_str()),
        [] => false,
    }
}

pub fn run(args: &[String], context: &mut Context) -> BuiltinResult {
    let (name, args) = (args[0].as_str(), &args[1..]);

    if matches!(name, "exit" | "dock") {
        let code = match args.first().map(|code| code.parse::<i32>()) {
            None => context.last_code,
            Some(Ok(code)) => code,
            Some(Err(_)) => {
                let message = format!("{name}: exit code must be a number");
                let _ = writeln!(context.err, "{}", context.theme.warn(&message));
                return BuiltinResult::Continue(2);
            }
        };
        return if context.isolated {
            BuiltinResult::Continue(code)
        } else {
            BuiltinResult::Exit(code)
        };
    }

    let result = match name {
        "cd" if context.isolated => Ok(()),
        "cd" => change_directory(args, context.out),
        "export" => export(args, context),
        "unset" => unset(args, context),
        "help" => print_help(context.theme, context.out).map_err(|error| error.to_string()),
        "clear" | "cls" => {
            let text = if context.theme.color {
                "\x1b[2J\x1b[1;1H"
            } else {
                "\n\n\n\n\n"
            };
            write!(context.out, "{text}").map_err(|error| error.to_string())
        }
        "flightlog" | "log" => {
            print_flightlog(context.theme, context.out).map_err(|error| error.to_string())
        }
        "ls" => list_directory(args.first(), context).map_err(|error| error.to_string()),
        _ => Err("not a built-in".to_string()),
    };

    match result {
        Ok(()) => BuiltinResult::Continue(0),
        Err(message) => {
            let message = format!("{name}: {message}");
            let _ = writeln!(context.err, "{}", context.theme.warn(&message));
            BuiltinResult::Continue(1)
        }
    }
}

fn change_directory(args: &[String], out: &mut dyn Write) -> Result<(), String> {
    let target = match args {
        [] => home_dir().ok_or("could not resolve home directory")?,
        [arg] if arg == "-" => env::var_os("OLDPWD")
            .map(PathBuf::from)
            .ok_or("no previous directory")?,
        [arg] => PathBuf::from(arg),
        _ => return Err("too many arguments (quote paths that contain spaces)".to_string()),
    };

    let previous = env::current_dir();
    env::set_current_dir(&target).map_err(|error| error.to_string())?;
    if let Ok(previous) = previous {
        env::set_var("OLDPWD", previous);
    }
    if let Ok(current) = env::current_dir() {
        env::set_var("PWD", current);
    }
    if args.first().is_some_and(|arg| arg == "-") {
        let _ = writeln!(out, "{}", target.display());
    }
    Ok(())
}

fn export(args: &[String], context: &mut Context) -> Result<(), String> {
    if args.is_empty() {
        let mut variables: Vec<_> = env::vars_os().collect();
        variables.sort();
        for (name, value) in variables {
            let (name, value) = (name.to_string_lossy(), value.to_string_lossy());
            writeln!(context.out, "{name}={value}").map_err(|error| error.to_string())?;
        }
        return Ok(());
    }

    for arg in args {
        let (name, value) = match arg.split_once('=') {
            Some((name, value)) => (name, Some(value)),
            None => (arg.as_str(), None),
        };
        if !is_name(name) {
            return Err(format!("not a valid name: {name}"));
        }
        // Every variable is already exported, so a bare name changes nothing.
        if let (Some(value), false) = (value, context.isolated) {
            env::set_var(name, value);
        }
    }
    Ok(())
}

fn unset(args: &[String], context: &Context) -> Result<(), String> {
    for name in args {
        if !is_name(name) {
            return Err(format!("not a valid name: {name}"));
        }
        if !context.isolated {
            env::remove_var(name);
        }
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

fn print_help(theme: &Theme, out: &mut dyn Write) -> io::Result<()> {
    writeln!(out, "{}", theme.nebula("Orbit Shell — built-in commands"))?;
    writeln!(out)?;
    writeln!(
        out,
        "  {}  change directory (no arg = home)",
        theme.accent("cd <dir>")
    )?;
    writeln!(out, "  {}  list files", theme.accent("ls [dir]"))?;
    writeln!(
        out,
        "  {}  mission log of past commands",
        theme.accent("flightlog")
    )?;
    writeln!(
        out,
        "  {}  set or remove a variable",
        theme.accent("export NAME=value / unset NAME")
    )?;
    writeln!(out, "  {}  clear the viewport", theme.accent("clear"))?;
    writeln!(out, "  {}  undock and exit", theme.accent("exit / dock"))?;
    writeln!(out)?;
    writeln!(
        out,
        "{}",
        theme.dim("Pipes are native: ls | grep orbit | wc -l")
    )?;
    writeln!(
        out,
        "{}",
        theme.dim("Prompt telemetry: ready · stable · debris field · <code>")
    )?;
    writeln!(
        out,
        "{}",
        theme.dim(
            "Use ↑/↓ for history · Tab to complete · Ctrl+R to search · → accepts comet trails"
        )
    )?;
    Ok(())
}

fn print_flightlog(theme: &Theme, out: &mut dyn Write) -> io::Result<()> {
    let path = crate::style::flightlog_path();
    let contents = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(_) => {
            writeln!(
                out,
                "{}",
                theme.dim("no flight data yet — launch a command first")
            )?;
            return Ok(());
        }
    };

    let entries: Vec<_> = contents
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();

    if entries.is_empty() {
        writeln!(
            out,
            "{}",
            theme.dim("no flight data yet — launch a command first")
        )?;
        return Ok(());
    }

    writeln!(out, "{}", theme.nebula("Mission log"))?;
    writeln!(
        out,
        "{}",
        theme.dim("────────────────────────────────────────")
    )?;

    let start = entries.len().saturating_sub(20);
    for (offset, line) in entries[start..].iter().enumerate() {
        let mission = start + offset + 1;
        let fields: Vec<&str> = line.split('\t').collect();
        match fields.as_slice() {
            [timestamp, command, duration] => {
                let when = format_elapsed(timestamp);
                let elapsed = format_duration(duration);
                writeln!(
                    out,
                    "{} {} {} {}",
                    theme.plasma(&format!("#{mission:03}")),
                    theme.dim(&when),
                    theme.accent(&elapsed),
                    command
                )?;
            }
            [timestamp, command] => {
                let when = format_elapsed(timestamp);
                writeln!(
                    out,
                    "{} {} {}",
                    theme.plasma(&format!("#{mission:03}")),
                    theme.dim(&when),
                    command
                )?;
            }
            _ => writeln!(out, "{} {}", theme.plasma(&format!("#{mission:03}")), line)?,
        }
    }
    Ok(())
}

fn list_directory(path: Option<&String>, context: &mut Context) -> io::Result<()> {
    let target = path.map_or(".", String::as_str);
    let mut names = Vec::new();
    for entry in fs::read_dir(target)?.filter_map(Result::ok) {
        let name = entry.file_name().to_string_lossy().to_string();
        if context.to_screen {
            names.push((name, entry.path().is_dir()));
        } else if !name.starts_with('.') {
            // Other programs get what the system `ls` would send them.
            names.push((name, false));
        }
    }
    names.sort_by_key(|(name, _)| name.to_lowercase());

    for (name, is_dir) in names {
        if is_dir {
            writeln!(context.out, "{}", context.theme.plasma(&format!("{name}/")))?;
        } else {
            writeln!(context.out, "{name}")?;
        }
    }
    Ok(())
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

fn home_dir() -> Option<PathBuf> {
    env::var_os("HOME").map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::handles;

    #[test]
    fn leaves_complex_ls_to_system() {
        let handles = |args: &[&str]| {
            let args: Vec<String> = args.iter().map(|arg| arg.to_string()).collect();
            handles(&args, false)
        };
        assert!(handles(&["ls"]));
        assert!(handles(&["ls", "src"]));
        assert!(!handles(&["ls", "-la"]));
        assert!(!handles(&["ls", "src", "docs"]));
        assert!(!handles(&["ls", "Cargo.toml"]));
        assert!(!handles(&["cargo"]));
    }
}
