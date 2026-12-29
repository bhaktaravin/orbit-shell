//! Turns parsed words into the strings a command receives.

use std::env;
use std::fs;
use std::path::{is_separator, Path};

use crate::parser::{Part, Word};
use crate::pipe::capture_output;

pub struct Expander<'a> {
    pub last_code: i32,
    pub lookup: &'a dyn Fn(&str) -> Option<String>,
}

pub fn env_lookup(name: &str) -> Option<String> {
    env::var_os(name).map(|value| value.to_string_lossy().into_owned())
}

/// Characters paired with whether they were quoted.
type Field = Vec<(char, bool)>;

impl Expander<'_> {
    /// Expands a word without splitting or globbing, as in `NAME=value`.
    pub fn single(&self, word: &Word) -> String {
        word.0.iter().map(|part| self.value(part).0).collect()
    }

    /// Expands an argument, which may become zero or more fields.
    pub fn fields(&self, word: &Word) -> Vec<String> {
        let mut fields: Vec<Field> = Vec::new();
        let mut current: Option<Field> = None;

        for part in &word.0 {
            let (value, quoted) = self.value(part);
            let splits = !quoted && !matches!(part, Part::Text { .. });
            if !splits {
                current
                    .get_or_insert_default()
                    .extend(value.chars().map(|ch| (ch, quoted)));
                continue;
            }
            for ch in value.chars() {
                if ch.is_ascii_whitespace() {
                    fields.extend(current.take());
                } else {
                    current.get_or_insert_default().push((ch, false));
                }
            }
        }

        fields.extend(current);
        fields.into_iter().flat_map(expand_glob).collect()
    }

    fn value(&self, part: &Part) -> (String, bool) {
        match part {
            Part::Text { text, quoted } => (text.clone(), *quoted),
            Part::Var { name, quoted } => ((self.lookup)(name).unwrap_or_default(), *quoted),
            Part::Status { quoted } => (self.last_code.to_string(), *quoted),
            Part::Subst { script, quoted } => (capture_output(script), *quoted),
            Part::Home => ((self.lookup)("HOME").unwrap_or_else(|| "~".into()), true),
        }
    }
}

/// Expands `*`, `?` and `[...]`. A pattern with no matches stays as typed.
fn expand_glob(field: Field) -> Vec<String> {
    let literal: String = field.iter().map(|(ch, _)| ch).collect();
    if !has_wildcard(&field) {
        return vec![literal];
    }

    // Extend the matching paths one directory level at a time.
    let mut paths = vec![String::new()];
    let mut rest = field.as_slice();
    while !rest.is_empty() {
        let name_end = rest
            .iter()
            .position(|(ch, _)| is_separator(*ch))
            .unwrap_or(rest.len());
        let separators = rest[name_end..]
            .iter()
            .take_while(|(ch, _)| is_separator(*ch))
            .count();
        let (name, after) = rest.split_at(name_end);
        let separator: String = after[..separators].iter().map(|(ch, _)| ch).collect();
        rest = &after[separators..];

        if has_wildcard(name) {
            let Some(pattern) = name_pattern(name) else {
                return vec![literal];
            };
            let shows_hidden = name[0].0 == '.';
            paths = paths
                .iter()
                .flat_map(|base| matching_names(base, &pattern, shows_hidden))
                .filter(|path| separator.is_empty() || Path::new(path).is_dir())
                .map(|path| path + &separator)
                .collect();
        } else {
            let name: String = name.iter().map(|(ch, _)| ch).collect();
            for path in &mut paths {
                path.push_str(&name);
                path.push_str(&separator);
            }
        }
    }

    paths.retain(|path| Path::new(path).symlink_metadata().is_ok());
    paths.sort();
    if paths.is_empty() {
        vec![literal]
    } else {
        paths
    }
}

fn has_wildcard(field: &[(char, bool)]) -> bool {
    field
        .iter()
        .any(|&(ch, quoted)| !quoted && matches!(ch, '*' | '?' | '['))
}

fn name_pattern(name: &[(char, bool)]) -> Option<glob::Pattern> {
    let mut pattern = String::new();
    let mut after_star = false;
    for &(ch, quoted) in name {
        let star = ch == '*' && !quoted;
        if quoted {
            pattern.push_str(&glob::Pattern::escape(ch.encode_utf8(&mut [0; 4])));
        } else if !(star && after_star) {
            // `**` means the same as `*` in sh, but not in the glob crate.
            pattern.push(ch);
        }
        after_star = star;
    }
    glob::Pattern::new(&pattern).ok()
}

fn matching_names(base: &str, pattern: &glob::Pattern, shows_hidden: bool) -> Vec<String> {
    let dir = if base.is_empty() { "." } else { base };
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| (shows_hidden || !name.starts_with('.')) && pattern.matches(name))
        .map(|name| format!("{base}{name}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse;

    fn expand(line: &str) -> Vec<String> {
        let lookup = |name: &str| match name {
            "HOME" => Some("/home/me".to_string()),
            "TWO" => Some("a  b".to_string()),
            "STAR" => Some("*".to_string()),
            _ => None,
        };
        let expander = Expander {
            last_code: 7,
            lookup: &lookup,
        };
        let steps = parse(line).unwrap();
        steps[0].stages[0]
            .words
            .iter()
            .flat_map(|word| expander.fields(word))
            .collect()
    }

    #[test]
    fn expands_variables() {
        assert_eq!(
            expand("e $HOME/x ${HOME}y $?"),
            ["e", "/home/me/x", "/home/mey", "7"]
        );
        assert_eq!(expand("e '$HOME' 5$ $"), ["e", "$HOME", "5$", "$"]);
    }

    #[test]
    fn splits_only_unquoted_values() {
        assert_eq!(expand("e $TWO"), ["e", "a", "b"]);
        assert_eq!(expand("e x${TWO}y"), ["e", "xa", "by"]);
        assert_eq!(expand("e \"$TWO\""), ["e", "a  b"]);
        assert_eq!(expand("e $NONE \"$NONE\" ''"), ["e", "", ""]);
    }

    #[test]
    fn removes_quotes_and_expands_tilde() {
        assert_eq!(expand("e 'my dir'/\"sub\""), ["e", "my dir/sub"]);
        assert_eq!(
            expand("e ~ ~/Code '~' a~"),
            ["e", "/home/me", "/home/me/Code", "~", "a~"]
        );
        assert_eq!(
            expand("export P=~/bin:~/x"),
            ["export", "P=/home/me/bin:/home/me/x"]
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn handles_escapes() {
        assert_eq!(
            expand("e my\\ dir \\$HOME \"\\$x\""),
            ["e", "my dir", "$HOME", "$x"]
        );
    }

    #[test]
    fn expands_globs() {
        // Tests run in the package root.
        assert_eq!(expand("e Cargo.*"), ["e", "Cargo.lock", "Cargo.toml"]);
        assert_eq!(
            expand("e 'Cargo.*' no-such-*"),
            ["e", "Cargo.*", "no-such-*"]
        );
        assert!(!expand("e *").contains(&".gitignore".to_string()));
        assert_eq!(
            expand("e .gitig* ./Cargo.t* s*c/"),
            ["e", ".gitignore", "./Cargo.toml", "src/"]
        );
        assert_eq!(expand("e */main.r?"), ["e", "src/main.rs"]);
        assert!(expand("e $STAR").len() > 2);
        assert_eq!(expand("e \"$STAR\""), ["e", "*"]);
        assert_eq!(expand("[ a ]"), ["[", "a", "]"]);
    }
}
