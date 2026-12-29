//! Parses a command line into pipelines the shell can run itself.
//!
//! Syntax outside the supported subset (loops, subshells, heredocs, background
//! jobs) is reported as [`ParseError::NeedsSh`] so the whole line can go to `sh`.

#[derive(Debug, PartialEq)]
pub enum ParseError {
    Syntax(String),
    NeedsSh,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Connector {
    Always,
    IfOk,
    IfFailed,
}

#[derive(Debug)]
pub struct Step {
    pub connector: Connector,
    pub stages: Vec<Command>,
}

#[derive(Debug, Default)]
pub struct Command {
    pub assignments: Vec<(String, Word)>,
    pub words: Vec<Word>,
    pub redirects: Vec<Redirect>,
    /// The text as typed, for the trajectory preview and the `sh` fallback.
    pub source: String,
    /// Uses an expansion only `sh` understands, such as `{a,b}`.
    pub needs_sh: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Word(pub Vec<Part>);

#[derive(Debug, Clone, PartialEq)]
pub enum Part {
    Text { text: String, quoted: bool },
    Var { name: String, quoted: bool },
    Status { quoted: bool },
    Subst { script: String, quoted: bool },
    Home,
}

#[derive(Debug, PartialEq)]
pub struct Redirect {
    pub fd: u8,
    pub target: Target,
}

#[derive(Debug, PartialEq)]
pub enum Target {
    Read(Word),
    Write(Word),
    Append(Word),
    Duplicate(u8),
}

const RESERVED: &[&str] = &[
    "!", "[[", "case", "for", "function", "if", "select", "time", "until", "while", "{",
];

/// Variables that `sh` computes itself, so they are missing from the environment.
const SH_VARIABLES: &[&str] = &[
    "EUID", "HOSTNAME", "IFS", "LINENO", "PPID", "RANDOM", "SECONDS", "UID",
];

pub fn parse(input: &str) -> Result<Vec<Step>, ParseError> {
    Parser { input, pos: 0 }.parse()
}

struct Parser<'a> {
    input: &'a str,
    pos: usize,
}

impl Parser<'_> {
    fn parse(mut self) -> Result<Vec<Step>, ParseError> {
        let mut steps = Vec::new();
        let mut connector = Connector::Always;
        let mut stages = Vec::new();

        loop {
            let command = self.command()?;
            let operator = self.operator()?;

            let Some(command) = command else {
                // Only a blank line or a trailing `;` may have nothing here.
                if operator.is_empty() && stages.is_empty() && connector == Connector::Always {
                    return Ok(steps);
                }
                let near = if operator.is_empty() {
                    "end of line"
                } else {
                    operator
                };
                return Err(ParseError::Syntax(format!("syntax error near {near}")));
            };
            stages.push(command);

            if operator == "|" {
                continue;
            }
            steps.push(Step {
                connector,
                stages: std::mem::take(&mut stages),
            });
            connector = match operator {
                "" => return Ok(steps),
                "&&" => Connector::IfOk,
                "||" => Connector::IfFailed,
                _ => Connector::Always,
            };
        }
    }

    fn operator(&mut self) -> Result<&'static str, ParseError> {
        let rest = self.rest();
        if rest.is_empty() || rest.starts_with('#') {
            return Ok("");
        }
        if rest.starts_with("|&") || rest.starts_with(";;") {
            return Err(ParseError::NeedsSh);
        }
        for operator in ["&&", "||", "|", ";"] {
            if rest.starts_with(operator) {
                self.pos += operator.len();
                return Ok(operator);
            }
        }
        // `&`, parentheses and newlines.
        Err(ParseError::NeedsSh)
    }

    fn command(&mut self) -> Result<Option<Command>, ParseError> {
        self.skip_blanks();
        let start = self.pos;
        let mut end = start;
        let mut command = Command::default();

        loop {
            self.skip_blanks();
            match self.peek() {
                None | Some('#' | '|' | '&' | ';' | '(' | ')' | '\n') => break,
                Some('<') => command
                    .redirects
                    .push(self.redirect(0, &mut command.needs_sh)?),
                Some('>') => command
                    .redirects
                    .push(self.redirect(1, &mut command.needs_sh)?),
                Some(_) => {
                    let word = self.word(&mut command.needs_sh)?;
                    let bare = word.bare_text();

                    if let (Some(text), Some('<' | '>')) = (bare, self.peek()) {
                        if text.bytes().all(|byte| byte.is_ascii_digit()) {
                            let fd = match text {
                                "0" => 0,
                                "1" => 1,
                                "2" => 2,
                                _ => return Err(ParseError::NeedsSh),
                            };
                            let redirect = self.redirect(fd, &mut command.needs_sh)?;
                            command.redirects.push(redirect);
                            end = self.pos;
                            continue;
                        }
                    }

                    if command.words.is_empty() {
                        if bare.is_some_and(|text| RESERVED.contains(&text)) {
                            return Err(ParseError::NeedsSh);
                        }
                        if let Some(assignment) = word.as_assignment() {
                            command.assignments.push(assignment);
                            end = self.pos;
                            continue;
                        }
                    }
                    command.words.push(word);
                }
            }
            end = self.pos;
        }

        if end == start {
            return Ok(None);
        }
        command.source = self.input[start..end].to_string();
        Ok(Some(command))
    }

    fn redirect(&mut self, fd: u8, needs_sh: &mut bool) -> Result<Redirect, ParseError> {
        let rest = self.rest();
        if ["<<", "<>", "<(", ">(", ">|"]
            .iter()
            .any(|unsupported| rest.starts_with(unsupported))
        {
            return Err(ParseError::NeedsSh);
        }

        if rest.starts_with(">&") || rest.starts_with("<&") {
            self.pos += 2;
            let target = match self.peek() {
                Some('1') => 1,
                Some('2') => 2,
                _ => return Err(ParseError::NeedsSh),
            };
            self.pos += 1;
            let ends = self
                .peek()
                .is_none_or(|ch| ch.is_whitespace() || "|&;<>()".contains(ch));
            if fd == 0 || !ends {
                return Err(ParseError::NeedsSh);
            }
            return Ok(Redirect {
                fd,
                target: Target::Duplicate(target),
            });
        }

        let append = rest.starts_with(">>");
        let read = rest.starts_with('<');
        // `0>` and `1<` are legal but rare enough to leave to `sh`.
        if read != (fd == 0) {
            return Err(ParseError::NeedsSh);
        }
        self.pos += if append { 2 } else { 1 };
        self.skip_blanks();
        if self.peek().is_none_or(|ch| "|&;<>()#\n".contains(ch)) {
            return Err(ParseError::Syntax("redirect needs a file name".into()));
        }

        let word = self.word(needs_sh)?;
        let target = if read {
            Target::Read(word)
        } else if append {
            Target::Append(word)
        } else {
            Target::Write(word)
        };
        Ok(Redirect { fd, target })
    }

    fn word(&mut self, needs_sh: &mut bool) -> Result<Word, ParseError> {
        let mut word = Word::default();
        let start = self.pos;

        while let Some(ch) = self.peek() {
            if ch.is_whitespace() || "|&;<>()".contains(ch) {
                break;
            }
            self.bump();
            match ch {
                '\'' => {
                    let rest = self.rest();
                    let close = rest.find('\'').ok_or_else(unclosed_quote)?;
                    word.push_text(&rest[..close], true);
                    self.pos += close + 1;
                }
                '"' => self.double_quoted(&mut word)?,
                '`' => return Err(ParseError::NeedsSh),
                '$' => self.dollar(&mut word, false, needs_sh)?,
                // Backslash separates paths on Windows, so it only escapes elsewhere.
                '\\' if !cfg!(windows) => {
                    let next = self.bump().unwrap_or('\\');
                    word.push_text(next.encode_utf8(&mut [0; 4]), true);
                }
                '~' if self.starts_tilde(start, &word) => match self.peek() {
                    Some(next)
                        if !next.is_whitespace()
                            && !std::path::is_separator(next)
                            && !"|&;<>():".contains(next) =>
                    {
                        // `~user` needs a password database lookup.
                        *needs_sh = true;
                        word.push_text("~", false);
                    }
                    _ => word.0.push(Part::Home),
                },
                '{' => {
                    let inner = self.rest().split(['}', ' ', '\t']).next().unwrap_or("");
                    if inner.contains(',') || inner.contains("..") {
                        *needs_sh = true;
                    }
                    word.push_text("{", false);
                }
                _ => word.push_text(ch.encode_utf8(&mut [0; 4]), false),
            }
        }

        Ok(word)
    }

    /// `~` expands at the start of a word, and after `=` or `:` in `NAME=value`.
    fn starts_tilde(&self, word_start: usize, word: &Word) -> bool {
        let before = &self.input[word_start..self.pos - 1];
        before.is_empty() || (before.ends_with(['=', ':']) && word.as_assignment().is_some())
    }

    fn double_quoted(&mut self, word: &mut Word) -> Result<(), ParseError> {
        word.push_text("", true);
        loop {
            match self.bump().ok_or_else(unclosed_quote)? {
                '"' => return Ok(()),
                '`' => return Err(ParseError::NeedsSh),
                '$' => self.dollar(word, true, &mut false)?,
                '\\' if !cfg!(windows)
                    && self.peek().is_some_and(|next| "\"\\$`".contains(next)) =>
                {
                    let next = self.bump().unwrap_or('\\');
                    word.push_text(next.encode_utf8(&mut [0; 4]), true);
                }
                ch => word.push_text(ch.encode_utf8(&mut [0; 4]), true),
            }
        }
    }

    /// Parses what follows a `$` that has already been consumed.
    fn dollar(
        &mut self,
        word: &mut Word,
        quoted: bool,
        needs_sh: &mut bool,
    ) -> Result<(), ParseError> {
        let rest = self.rest();
        match self.peek() {
            Some('?') => {
                self.pos += 1;
                word.0.push(Part::Status { quoted });
            }
            Some('{') => {
                let close = rest.find('}').ok_or(ParseError::NeedsSh)?;
                let name = &rest[1..close];
                if name == "?" {
                    word.0.push(Part::Status { quoted });
                } else if is_name(name) && !SH_VARIABLES.contains(&name) {
                    let name = name.to_string();
                    word.0.push(Part::Var { name, quoted });
                } else {
                    return Err(ParseError::NeedsSh);
                }
                self.pos += close + 1;
            }
            Some('(') => {
                if rest.starts_with("((") {
                    return Err(ParseError::NeedsSh);
                }
                let close = matching_paren(rest).ok_or(ParseError::NeedsSh)?;
                let script = rest[1..close].to_string();
                word.0.push(Part::Subst { script, quoted });
                self.pos += close + 1;
            }
            Some(ch) if ch == '_' || ch.is_ascii_alphabetic() => {
                let length = rest
                    .find(|ch: char| ch != '_' && !ch.is_ascii_alphanumeric())
                    .unwrap_or(rest.len());
                let name = rest[..length].to_string();
                if SH_VARIABLES.contains(&name.as_str()) {
                    if quoted {
                        return Err(ParseError::NeedsSh);
                    }
                    *needs_sh = true;
                }
                word.0.push(Part::Var { name, quoted });
                self.pos += length;
            }
            Some(ch) if ch.is_ascii_digit() || "@*#$!-".contains(ch) => {
                return Err(ParseError::NeedsSh)
            }
            Some('\'' | '"') if !quoted => return Err(ParseError::NeedsSh),
            _ => word.push_text("$", quoted),
        }
        Ok(())
    }

    fn rest(&self) -> &str {
        &self.input[self.pos..]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn bump(&mut self) -> Option<char> {
        let ch = self.peek()?;
        self.pos += ch.len_utf8();
        Some(ch)
    }

    fn skip_blanks(&mut self) {
        while self
            .peek()
            .is_some_and(|ch| ch.is_whitespace() && ch != '\n')
        {
            self.bump();
        }
    }
}

impl Word {
    fn push_text(&mut self, text: &str, quoted: bool) {
        if let Some(Part::Text {
            text: last,
            quoted: last_quoted,
        }) = self.0.last_mut()
        {
            if *last_quoted == quoted {
                last.push_str(text);
                return;
            }
        }
        self.0.push(Part::Text {
            text: text.to_string(),
            quoted,
        });
    }

    /// The word's text, if it is a single unquoted literal.
    fn bare_text(&self) -> Option<&str> {
        match self.0.as_slice() {
            [Part::Text {
                text,
                quoted: false,
            }] => Some(text),
            _ => None,
        }
    }

    /// Splits a `NAME=value` word.
    pub fn as_assignment(&self) -> Option<(String, Word)> {
        let Some(Part::Text {
            text,
            quoted: false,
        }) = self.0.first()
        else {
            return None;
        };
        let (name, value) = text.split_once('=')?;
        if !is_name(name) {
            return None;
        }
        let mut word = Word::default();
        word.push_text(value, false);
        word.0.extend_from_slice(&self.0[1..]);
        Some((name.to_string(), word))
    }
}

fn unclosed_quote() -> ParseError {
    ParseError::Syntax("unclosed quote".into())
}

pub fn is_name(text: &str) -> bool {
    !text.starts_with(|ch: char| ch.is_ascii_digit())
        && !text.is_empty()
        && text
            .chars()
            .all(|ch| ch == '_' || ch.is_ascii_alphanumeric())
}

/// Index of the `)` closing the `(` that `text` starts with.
fn matching_paren(text: &str) -> Option<usize> {
    let mut depth = 0;
    let mut quote = None;
    let mut chars = text.char_indices();

    while let Some((index, ch)) = chars.next() {
        match (quote, ch) {
            (Some('\''), '\'') | (Some('"'), '"') => quote = None,
            (Some('\''), _) => {}
            (_, '\\') => {
                chars.next();
            }
            (Some(_), _) => {}
            (None, '\'' | '"') => quote = Some(ch),
            (None, '(') => depth += 1,
            (None, ')') => {
                depth -= 1;
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
    }
    None
}

/// Byte range of the command around `pos`, for completion.
pub fn current_stage(line: &str, pos: usize) -> (usize, usize) {
    let pos = pos.min(line.len());
    let mut stage_start = 0;
    let mut in_single = false;
    let mut in_double = false;
    let mut previous = ' ';

    for (index, ch) in line.char_indices() {
        let separator = match ch {
            '\'' if !in_double => {
                in_single = !in_single;
                false
            }
            '"' if !in_single => {
                in_double = !in_double;
                false
            }
            '|' | ';' => !in_single && !in_double,
            // The `&` in `2>&1` does not end a command.
            '&' => !in_single && !in_double && previous != '>',
            _ => false,
        };
        if separator {
            if index >= pos {
                return (stage_start, index);
            }
            stage_start = index + ch.len_utf8();
        }
        previous = ch;
    }

    (stage_start, line.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sources(input: &str) -> Vec<(Connector, Vec<String>)> {
        parse(input)
            .unwrap()
            .into_iter()
            .map(|step| {
                let stages = step.stages.into_iter().map(|stage| stage.source).collect();
                (step.connector, stages)
            })
            .collect()
    }

    #[test]
    fn splits_steps_and_stages() {
        use Connector::*;
        assert_eq!(
            sources("ls | grep orbit && echo 'a|b' || pwd; date;"),
            [
                (Always, vec!["ls".to_string(), "grep orbit".to_string()]),
                (IfOk, vec!["echo 'a|b'".to_string()]),
                (IfFailed, vec!["pwd".to_string()]),
                (Always, vec!["date".to_string()]),
            ]
        );
    }

    #[test]
    fn ignores_comments_and_blank_lines() {
        assert!(parse("").unwrap().is_empty());
        assert!(parse("# (note").unwrap().is_empty());
        assert_eq!(sources("ls # all")[0].1, ["ls"]);
        assert_eq!(sources("echo a#b")[0].1, ["echo a#b"]);
    }

    #[test]
    fn reports_syntax_errors() {
        for line in [
            "| ls",
            "ls |",
            "ls &&",
            "&& ls",
            "a && || b",
            "; ls",
            "echo 'a",
            "echo \"a",
            "ls >",
        ] {
            assert!(
                matches!(parse(line), Err(ParseError::Syntax(_))),
                "{line} should be a syntax error"
            );
        }
    }

    #[test]
    fn leaves_complex_syntax_to_sh() {
        for line in [
            "for f in a; do echo $f; done",
            "(cd /tmp; ls)",
            "sleep 1 &",
            "cat << EOF",
            "echo `date`",
            "echo $((1 + 2))",
            "echo ${HOME:-x}",
            "if true; then ls; fi",
            "f() { ls; }",
            "! false",
            "ls &> out",
            "echo \"$RANDOM\"",
        ] {
            assert_eq!(parse(line).unwrap_err(), ParseError::NeedsSh, "{line}");
        }
    }

    #[test]
    fn flags_commands_only_sh_can_expand() {
        let needs_sh = |line| parse(line).unwrap()[0].stages[0].needs_sh;
        assert!(needs_sh("mkdir {a,b}"));
        assert!(needs_sh("ls ~root"));
        assert!(needs_sh("echo $RANDOM"));
        assert!(!needs_sh("find . -exec echo {} +"));
        assert!(!needs_sh("echo '{a,b}'"));
    }

    #[test]
    fn parses_redirects() {
        let steps = parse("cmd < in 2>&1 >>out 2").unwrap();
        let command = &steps[0].stages[0];
        assert_eq!(command.words.len(), 2);
        assert_eq!(command.redirects.len(), 3);
        assert!(matches!(command.redirects[0].target, Target::Read(_)));
        assert_eq!(
            command.redirects[1],
            Redirect {
                fd: 2,
                target: Target::Duplicate(1)
            }
        );
        assert!(matches!(command.redirects[2].target, Target::Append(_)));
    }

    #[test]
    fn separates_assignments_from_arguments() {
        let steps = parse("A=1 B= env C=3").unwrap();
        let command = &steps[0].stages[0];
        assert_eq!(command.assignments.len(), 2);
        assert_eq!(command.words.len(), 2);
    }

    #[test]
    fn finds_stage_for_completion() {
        assert_eq!(current_stage("ls | grep orbit", 13), (4, 15));
        assert_eq!(current_stage("cd a && ls b; pwd", 10), (7, 12));
        assert_eq!(current_stage("ls 2>&1 foo", 11), (0, 11));
    }
}
