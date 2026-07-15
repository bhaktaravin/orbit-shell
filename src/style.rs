use std::env;
use std::path::{Path, PathBuf};

#[derive(Clone)]
pub struct Theme {
    pub color: bool,
}

impl Theme {
    pub fn from_env() -> Self {
        let no_color = env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty());
        Self { color: !no_color }
    }

    pub fn nebula(&self, text: &str) -> String {
        if self.color {
            format!("\x1b[38;5;45m{text}\x1b[0m")
        } else {
            text.to_string()
        }
    }

    pub fn plasma(&self, text: &str) -> String {
        if self.color {
            format!("\x1b[38;5;177m{text}\x1b[0m")
        } else {
            text.to_string()
        }
    }

    pub fn dim(&self, text: &str) -> String {
        if self.color {
            format!("\x1b[2m{text}\x1b[0m")
        } else {
            text.to_string()
        }
    }

    pub fn accent(&self, text: &str) -> String {
        if self.color {
            format!("\x1b[38;5;213m{text}\x1b[0m")
        } else {
            text.to_string()
        }
    }

    pub fn warn(&self, text: &str) -> String {
        if self.color {
            format!("\x1b[38;5;220m{text}\x1b[0m")
        } else {
            text.to_string()
        }
    }

    pub fn stable(&self, text: &str) -> String {
        if self.color {
            format!("\x1b[38;5;84m{text}\x1b[0m")
        } else {
            text.to_string()
        }
    }

    pub fn debris(&self, text: &str) -> String {
        if self.color {
            format!("\x1b[38;5;203m{text}\x1b[0m")
        } else {
            text.to_string()
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct OrbitStatus {
    last_code: Option<i32>,
}

impl OrbitStatus {
    pub fn record(&mut self, code: i32) {
        self.last_code = Some(code);
    }

    pub fn render(&self, theme: &Theme) -> String {
        match self.last_code {
            None => theme.dim("ready"),
            Some(0) => theme.stable("stable"),
            Some(code) => theme.debris(&format!("debris field · {code}")),
        }
    }
}

pub fn print_banner(theme: &Theme) {
    let art = if theme.color {
        format!(
            "{}\n{}\n",
            theme.nebula("    ╭─────────────────────────────────────╮"),
            theme.nebula("    │  ◉  ORBIT SHELL  ·  trajectory mode │")
        ) + &format!("{}\n", theme.nebula("    ╰─────────────────────────────────────╯"))
    } else {
        "    +-------------------------------------+\n\
         |  (*) ORBIT SHELL  -  trajectory mode |\n\
         +-------------------------------------+\n"
            .to_string()
    };

    print!("{art}");
    println!("{}", theme.dim("native pipes · flight log · type 'help' to dock"));
    println!();
}

pub fn orbit_prompt(theme: &Theme, cwd: &Path, status: &OrbitStatus) -> String {
    let home = home_dir().unwrap_or_else(|| PathBuf::from("/"));
    let path = shorten_path(cwd, &home);
    let telemetry = status.render(theme);
    let branch = git_branch(cwd);

    if theme.color {
        let git_part = match &branch {
            Some(b) => format!(" {}", theme.accent(&format!("({b})"))),
            None => String::new(),
        };
        format!(
            "{} {} {}{} {} ",
            theme.nebula("◉"),
            telemetry,
            theme.plasma(&path),
            git_part,
            theme.dim("∿")
        )
    } else {
        let git_part = match &branch {
            Some(b) => format!(" ({b})"),
            None => String::new(),
        };
        format!("(*) [{telemetry}] {path}{git_part} > ")
    }
}

fn git_branch(cwd: &Path) -> Option<String> {
    let mut dir = cwd.to_path_buf();
    loop {
        let head = dir.join(".git").join("HEAD");
        if head.is_file() {
            let contents = std::fs::read_to_string(&head).ok()?;
            let contents = contents.trim();
            if let Some(refpath) = contents.strip_prefix("ref: refs/heads/") {
                return Some(refpath.to_string());
            }
            // Detached HEAD — show short hash
            return Some(contents.chars().take(7).collect());
        }
        if !dir.pop() {
            return None;
        }
    }
}

pub fn print_trajectory(theme: &Theme, stages: &[String]) {
    if stages.len() < 2 {
        return;
    }

    let chain: Vec<String> = stages
        .iter()
        .map(|stage| theme.accent(stage))
        .collect();

    let arrow = if theme.color { " ══▶ " } else { " -> " };
    println!("{}", theme.dim(&format!("∿ {}", chain.join(arrow))));
}

fn shorten_path(cwd: &Path, home: &Path) -> String {
    if let Ok(stripped) = cwd.strip_prefix(home) {
        let rest = stripped.to_string_lossy();
        if rest.is_empty() {
            "~".to_string()
        } else {
            format!("~/{rest}")
        }
    } else {
        cwd.to_string_lossy().to_string()
    }
}

fn home_dir() -> Option<PathBuf> {
    env::var_os("HOME").map(PathBuf::from)
}

pub fn history_path() -> PathBuf {
    env::var_os("ORBIT_HISTORY")
        .map(PathBuf::from)
        .or_else(|| home_dir().map(|h| h.join(".orbit_history")))
        .unwrap_or_else(|| PathBuf::from(".orbit_history"))
}

pub fn flightlog_path() -> PathBuf {
    env::var_os("ORBIT_FLIGHTLOG")
        .map(PathBuf::from)
        .or_else(|| home_dir().map(|h| h.join(".orbit_flightlog")))
        .unwrap_or_else(|| PathBuf::from(".orbit_flightlog"))
}
