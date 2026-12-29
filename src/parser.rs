const BUILTIN_COMMANDS: &[&str] = &[
    "cd",
    "clear",
    "cls",
    "dock",
    "exit",
    "flightlog",
    "help",
    "log",
    "ls",
];

/// Splits a line into pipeline stages. Lines that chain commands with `&&`,
/// `||` or `;` stay whole, because `sh` has to apply their precedence.
pub fn parse_pipeline(input: &str) -> Vec<String> {
    let mut stages = Vec::new();
    if contains_list_operators(input) {
        push_stage(&mut stages, input);
        return stages;
    }

    let mut current = String::new();
    let mut in_single = false;
    let mut in_double = false;

    for ch in input.chars() {
        match ch {
            '\'' if !in_double => {
                in_single = !in_single;
                current.push(ch);
            }
            '"' if !in_single => {
                in_double = !in_double;
                current.push(ch);
            }
            '|' if !in_single && !in_double => {
                push_stage(&mut stages, &current);
                current.clear();
            }
            _ => current.push(ch),
        }
    }

    push_stage(&mut stages, &current);
    stages
}

fn push_stage(stages: &mut Vec<String>, raw: &str) {
    let trimmed = raw.trim();
    if !trimmed.is_empty() {
        stages.push(trimmed.to_string());
    }
}

fn contains_list_operators(input: &str) -> bool {
    let mut in_single = false;
    let mut in_double = false;
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        match ch {
            '\'' if !in_double => in_single = !in_single,
            '"' if !in_single => in_double = !in_double,
            ';' if !in_single && !in_double => return true,
            '&' | '|' if !in_single && !in_double && chars.peek() == Some(&ch) => return true,
            _ => {}
        }
    }

    false
}

/// Splits a built-in's command line into words, removing quotes and expanding
/// a leading unquoted `~`. Returns `None` if a quote is left open.
pub fn split_words(input: &str, home: Option<&str>) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut in_word = false;
    let mut quote: Option<char> = None;
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        match (quote, ch) {
            (Some(open), _) if ch == open => quote = None,
            // Backslash separates paths on Windows, so it only escapes elsewhere.
            (Some('"'), '\\')
                if !cfg!(windows) && matches!(chars.peek(), Some('"' | '\\' | '$' | '`')) =>
            {
                current.extend(chars.next());
            }
            (Some(_), _) => current.push(ch),
            (None, '\'' | '"') => {
                quote = Some(ch);
                in_word = true;
            }
            (None, '\\') if !cfg!(windows) => {
                current.extend(chars.next());
                in_word = true;
            }
            (None, _) if ch.is_whitespace() => {
                if in_word {
                    words.push(std::mem::take(&mut current));
                    in_word = false;
                }
            }
            (None, '~') if !in_word => {
                let ends_prefix = chars
                    .peek()
                    .is_none_or(|&next| next.is_whitespace() || std::path::is_separator(next));
                match home {
                    Some(home) if ends_prefix => current.push_str(home),
                    _ => current.push(ch),
                }
                in_word = true;
            }
            (None, _) => {
                current.push(ch);
                in_word = true;
            }
        }
    }

    if quote.is_some() {
        return None;
    }
    if in_word {
        words.push(current);
    }
    Some(words)
}

pub fn contains_shell_operators(input: &str) -> bool {
    let mut in_single = false;
    let mut in_double = false;
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        match ch {
            '\'' if !in_double => in_single = !in_single,
            '"' if !in_single => in_double = !in_double,
            '|' if !in_single && !in_double => return true,
            '&' if !in_single && !in_double => {
                if chars.peek() == Some(&'&') {
                    return true;
                }
            }
            ';' if !in_single && !in_double => return true,
            '>' | '<' if !in_single && !in_double => return true,
            _ => {}
        }
    }

    false
}

pub fn is_builtin_command(input: &str) -> bool {
    first_word(input).is_some_and(|word| BUILTIN_COMMANDS.contains(&word))
}

pub fn should_run_builtin(input: &str) -> bool {
    !contains_shell_operators(input) && is_builtin_command(input)
}

pub fn current_stage(line: &str, pos: usize) -> (usize, usize) {
    let pos = pos.min(line.len());
    let mut stage_start = 0;
    let mut in_single = false;
    let mut in_double = false;

    for (index, ch) in line.char_indices() {
        if index >= pos {
            break;
        }

        match ch {
            '\'' if !in_double => in_single = !in_single,
            '"' if !in_single => in_double = !in_double,
            '|' if !in_single && !in_double => stage_start = index + ch.len_utf8(),
            _ => {}
        }
    }

    let stage_end = line[pos..]
        .char_indices()
        .find_map(|(offset, ch)| {
            let absolute = pos + offset;
            match ch {
                '|' if !in_single && !in_double => Some(absolute),
                _ => None,
            }
        })
        .unwrap_or(line.len());

    (stage_start, stage_end)
}

fn first_word(input: &str) -> Option<&str> {
    input.split_whitespace().next()
}

#[cfg(test)]
mod tests {
    use super::{
        contains_shell_operators, current_stage, is_builtin_command, parse_pipeline,
        should_run_builtin, split_words,
    };

    #[test]
    fn splits_simple_pipeline() {
        assert_eq!(
            parse_pipeline("ls | grep orbit | wc -l"),
            vec![
                "ls".to_string(),
                "grep orbit".to_string(),
                "wc -l".to_string()
            ]
        );
    }

    #[test]
    fn ignores_pipes_inside_quotes() {
        assert_eq!(
            parse_pipeline("echo \"a|b\" | wc"),
            vec!["echo \"a|b\"".to_string(), "wc".to_string()]
        );
    }

    #[test]
    fn keeps_command_lists_whole() {
        for line in [
            "false || echo hi",
            "true && ls | wc -l",
            "echo a; echo b | cat",
        ] {
            assert_eq!(parse_pipeline(line), vec![line.to_string()]);
        }
        assert_eq!(parse_pipeline("echo 'a||b;c' | wc").len(), 2);
        assert_eq!(parse_pipeline("ls nope 2>&1 | wc").len(), 2);
    }

    #[test]
    fn splits_quoted_words() {
        let words = |input| split_words(input, Some("/home/me")).unwrap();
        assert_eq!(words("cd \"my dir\""), ["cd", "my dir"]);
        assert_eq!(words("cd 'my dir'/sub"), ["cd", "my dir/sub"]);
        assert_eq!(words("cd ''"), ["cd", ""]);
        assert!(split_words("cd \"my dir", None).is_none());
    }

    #[cfg(not(windows))]
    #[test]
    fn splits_escaped_words() {
        assert_eq!(split_words("cd my\\ dir", None).unwrap(), ["cd", "my dir"]);
    }

    #[test]
    fn expands_only_leading_unquoted_tilde() {
        let words = |input| split_words(input, Some("/home/me")).unwrap();
        assert_eq!(words("cd ~"), ["cd", "/home/me"]);
        assert_eq!(words("cd ~/Code"), ["cd", "/home/me/Code"]);
        assert_eq!(words("cd '~'"), ["cd", "~"]);
        assert_eq!(words("cd a~"), ["cd", "a~"]);
        assert_eq!(words("cd ~other"), ["cd", "~other"]);
    }

    #[test]
    fn detects_shell_operators() {
        assert!(contains_shell_operators("cd /tmp && ls"));
        assert!(contains_shell_operators("echo \"a|b\" | wc"));
        assert!(!contains_shell_operators("echo \"a|b\""));
    }

    #[test]
    fn defers_chained_cd_to_shell() {
        assert!(is_builtin_command("cd /tmp"));
        assert!(!should_run_builtin("cd /tmp && ls"));
    }

    #[test]
    fn finds_pipeline_stage_for_completion() {
        assert_eq!(current_stage("ls | grep orbit", 13), (4, 15));
    }
}
