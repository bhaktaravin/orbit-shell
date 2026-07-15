const BUILTIN_COMMANDS: &[&str] = &[
    "alias", "cd", "clear", "cls", "dock", "exit", "export", "flightlog", "help", "log", "ls",
    "unalias", "unset",
];

pub fn parse_pipeline(input: &str) -> Vec<String> {
    let mut stages = Vec::new();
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
        should_run_builtin,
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
