use std::borrow::Cow::{self, Borrowed, Owned};
use std::env;
use std::fs;
use std::path::Path;

use rustyline::completion::{Completer, FilenameCompleter, Pair};
use rustyline::highlight::Highlighter;
use rustyline::hint::HistoryHinter;
use rustyline::validate::MatchingBracketValidator;
use rustyline::Context;
use rustyline::Result;
use rustyline::{Completer as CompleterDerive, Helper, Hinter as HinterDerive, Validator};

use crate::parser::current_stage;
use crate::style::Theme;

const BUILTINS: &[&str] = &[
    "alias", "cd", "clear", "cls", "dock", "exit", "export", "flightlog", "help", "log", "ls",
    "unalias", "unset",
];

pub struct ConstellationCompleter {
    filename: FilenameCompleter,
    commands: Vec<String>,
}

impl ConstellationCompleter {
    pub fn new() -> Self {
        Self {
            filename: FilenameCompleter::new(),
            commands: build_command_catalog(),
        }
    }
}

impl Default for ConstellationCompleter {
    fn default() -> Self {
        Self::new()
    }
}

impl Completer for ConstellationCompleter {
    type Candidate = Pair;

    fn complete(&self, line: &str, pos: usize, ctx: &Context<'_>) -> Result<(usize, Vec<Pair>)> {
        let (stage_start, stage_end) = current_stage(line, pos);
        let stage = &line[stage_start..stage_end];
        let pos_in_stage = pos.saturating_sub(stage_start);

        if completing_command_word(stage, pos_in_stage) {
            let (word_start, prefix) = word_at(stage, pos_in_stage);
            let abs_start = stage_start + word_start;
            let matches: Vec<Pair> = self
                .commands
                .iter()
                .filter(|name| name.starts_with(prefix))
                .map(|name| Pair {
                    display: name.clone(),
                    replacement: name.clone(),
                })
                .collect();
            return Ok((abs_start, matches));
        }

        self.filename.complete(line, pos, ctx)
    }
}

#[derive(Helper, CompleterDerive, HinterDerive, Validator)]
pub struct OrbitHelper {
    #[rustyline(Completer)]
    completer: ConstellationCompleter,
    #[rustyline(Hinter)]
    hinter: HistoryHinter,
    #[rustyline(Validator)]
    validator: MatchingBracketValidator,
    theme: Theme,
}

impl OrbitHelper {
    pub fn new(theme: &Theme) -> Self {
        Self {
            completer: ConstellationCompleter::new(),
            hinter: HistoryHinter::new(),
            validator: MatchingBracketValidator::new(),
            theme: theme.clone(),
        }
    }
}

impl Highlighter for OrbitHelper {
    fn highlight_hint<'h>(&self, hint: &'h str) -> Cow<'h, str> {
        if self.theme.color {
            Owned(format!("\x1b[2m\x1b[38;5;177m{hint}\x1b[0m"))
        } else {
            Borrowed(hint)
        }
    }
}

fn completing_command_word(stage: &str, pos: usize) -> bool {
    let before = stage[..pos.min(stage.len())].trim_start();
    !before.chars().any(|ch| ch.is_whitespace())
}

fn word_at(text: &str, pos: usize) -> (usize, &str) {
    let pos = pos.min(text.len());
    let leading = text.len() - text.trim_start().len();
    let start = text[..pos]
        .char_indices()
        .rev()
        .find_map(|(index, ch)| {
            if ch.is_whitespace() {
                Some(index + ch.len_utf8())
            } else {
                None
            }
        })
        .unwrap_or(0)
        .max(leading);
    (start, &text[start..pos])
}

fn build_command_catalog() -> Vec<String> {
    let mut names: Vec<String> = BUILTINS.iter().map(|name| (*name).to_string()).collect();

    if let Some(paths) = env::var_os("PATH") {
        for dir in env::split_paths(&paths) {
            collect_executables(&dir, &mut names);
        }
    }

    names.sort_by(|left, right| left.to_lowercase().cmp(&right.to_lowercase()));
    names.dedup_by(|left, right| left.eq_ignore_ascii_case(right));
    names
}

fn collect_executables(dir: &Path, names: &mut Vec<String>) {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(_) => return,
    };

    for entry in entries.filter_map(|entry| entry.ok()) {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = entry.metadata().ok().map(|meta| meta.permissions().mode());
            if mode.is_none_or(|mode| mode & 0o111 == 0) {
                continue;
            }
        }

        if let Some(name) = path.file_name().and_then(|name| name.to_str()) {
            names.push(name.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{completing_command_word, word_at};

    #[test]
    fn detects_first_word_completion() {
        assert!(completing_command_word("fl", 2));
        assert!(completing_command_word(" cargo", 6));
        assert!(!completing_command_word("cd src", 6));
    }

    #[test]
    fn extracts_partial_word() {
        assert_eq!(word_at("cd src", 6), (3, "src"));
        assert_eq!(word_at("fl", 2), (0, "fl"));
    }
}
