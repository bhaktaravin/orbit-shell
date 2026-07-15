use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::PathBuf;

pub struct OrbitConfig {
    pub aliases: HashMap<String, String>,
}

impl OrbitConfig {
    pub fn load() -> Self {
        let mut config = Self {
            aliases: HashMap::new(),
        };
        if let Some(path) = orbitrc_path() {
            if let Ok(contents) = fs::read_to_string(&path) {
                config.parse(&contents);
            }
        }
        config
    }

    fn parse(&mut self, contents: &str) {
        for line in contents.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }

            if let Some(rest) = line.strip_prefix("alias ") {
                if let Some((name, value)) = parse_alias(rest) {
                    self.aliases.insert(name, value);
                }
            } else if let Some(rest) = line.strip_prefix("export ") {
                if let Some((key, value)) = rest.split_once('=') {
                    let value = unquote(value);
                    env::set_var(key.trim(), &value);
                }
            }
        }
    }

    pub fn add_alias(&mut self, name: String, value: String) {
        self.aliases.insert(name, value);
    }

    pub fn remove_alias(&mut self, name: &str) -> bool {
        self.aliases.remove(name).is_some()
    }

    pub fn expand_alias(&self, input: &str) -> String {
        let first_word = input.split_whitespace().next().unwrap_or("");
        if let Some(expansion) = self.aliases.get(first_word) {
            let rest = input[first_word.len()..].to_string();
            format!("{expansion}{rest}")
        } else {
            input.to_string()
        }
    }

    pub fn save_aliases(&self) {
        let Some(path) = orbitrc_path() else {
            return;
        };

        let existing = fs::read_to_string(&path).unwrap_or_default();

        // Rebuild file: keep non-alias lines, replace alias section
        let mut lines: Vec<String> = existing
            .lines()
            .filter(|l| {
                let trimmed = l.trim();
                !trimmed.starts_with("alias ")
            })
            .map(|l| l.to_string())
            .collect();

        // Append current aliases
        let mut alias_keys: Vec<&String> = self.aliases.keys().collect();
        alias_keys.sort();
        for key in alias_keys {
            let value = &self.aliases[key];
            if value.contains(' ') {
                lines.push(format!("alias {key}=\"{value}\""));
            } else {
                lines.push(format!("alias {key}={value}"));
            }
        }

        let _ = fs::write(&path, lines.join("\n") + "\n");
    }
}

fn parse_alias(input: &str) -> Option<(String, String)> {
    let (name, value) = input.split_once('=')?;
    let name = name.trim().to_string();
    let value = unquote(value.trim());
    if name.is_empty() {
        return None;
    }
    Some((name, value))
}

fn unquote(s: &str) -> String {
    let s = s.trim();
    if (s.starts_with('"') && s.ends_with('"')) || (s.starts_with('\'') && s.ends_with('\'')) {
        s[1..s.len() - 1].to_string()
    } else {
        s.to_string()
    }
}

fn orbitrc_path() -> Option<PathBuf> {
    env::var_os("ORBIT_RC")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".orbitrc")))
}
