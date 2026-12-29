//! Runs parsed command lines.

use std::fs::{File, OpenOptions};
use std::io::{self, PipeReader, PipeWriter, Write};
use std::process::{Child, Command as Process, ExitStatus, Stdio};
use std::thread::{self, JoinHandle};

use crate::builtins::{self, BuiltinResult};
use crate::expand::{env_lookup, Expander};
use crate::parser::{Command, Connector, Step, Target};
use crate::style::{self, Theme};

/// Commands that exist only inside `sh`, so they have no program to start.
const SH_COMMANDS: &[&str] = &[
    ".", ":", "command", "eval", "exec", "hash", "read", "set", "source", "times", "trap", "type",
    "ulimit", "umask", "wait",
];

pub enum Outcome {
    Finished(i32),
    Exit(i32),
}

/// Runs each step in order, honouring `&&`, `||` and `;`.
pub fn run_steps(steps: &[Step], mut last_code: i32, theme: &Theme) -> Outcome {
    for step in steps {
        let runs = match step.connector {
            Connector::Always => true,
            Connector::IfOk => last_code == 0,
            Connector::IfFailed => last_code != 0,
        };
        if !runs {
            continue;
        }

        style::print_trajectory(theme, &step.stages);
        let result = run_pipeline(&step.stages, last_code, theme);
        last_code = result.code;
        if result.exit {
            return Outcome::Exit(last_code);
        }
        if result.interrupted {
            // Ctrl+C stops the rest of the line, and leaves the cursor after `^C`.
            println!();
            break;
        }
    }
    Outcome::Finished(last_code)
}

/// Hands a whole line to the system shell.
pub fn run_in_system_shell(line: &str) -> i32 {
    match system_shell(line).status() {
        Ok(status) => {
            if was_interrupted(status) {
                println!();
            }
            exit_code(status)
        }
        Err(error) => {
            eprintln!("orbit-shell: {error}");
            127
        }
    }
}

/// Output of a `$(...)` script, without its trailing newlines.
pub fn capture_output(script: &str) -> String {
    match system_shell(script).stderr(Stdio::inherit()).output() {
        Ok(output) => String::from_utf8_lossy(&output.stdout)
            .replace('\0', "")
            .trim_end_matches(['\r', '\n'])
            .to_string(),
        Err(error) => {
            eprintln!("orbit-shell: {error}");
            String::new()
        }
    }
}

#[derive(Default)]
struct PipelineResult {
    code: i32,
    exit: bool,
    interrupted: bool,
}

enum Running {
    Child(Child),
    Builtin(JoinHandle<()>, i32),
    Done { code: i32, exit: bool },
}

fn run_pipeline(stages: &[Command], last_code: i32, theme: &Theme) -> PipelineResult {
    let mut running = Vec::new();
    let mut input = Input::Inherit;

    for (index, stage) in stages.iter().enumerate() {
        let is_last = index + 1 == stages.len();
        let mut next_input = Input::Inherit;
        let mut output = Output::Stdout;
        if !is_last {
            match io::pipe() {
                Ok((reader, writer)) => {
                    next_input = Input::Pipe(reader);
                    output = Output::Pipe(writer);
                }
                Err(error) => {
                    eprintln!("orbit-shell: {error}");
                    running.push(Running::Done {
                        code: 1,
                        exit: false,
                    });
                    break;
                }
            }
        }

        let streams = Streams {
            input: std::mem::replace(&mut input, next_input),
            output,
            error: Output::Stderr,
        };
        let stage = Stage {
            command: stage,
            last_code,
            piped: stages.len() > 1,
            theme,
        };
        running.push(stage.start(streams).unwrap_or_else(|message| {
            eprintln!("{}", theme.warn(&message));
            Running::Done {
                code: 1,
                exit: false,
            }
        }));
    }
    // If the loop stopped early, the last reader must close or writers block.
    drop(input);

    let mut result = PipelineResult::default();
    for stage in running {
        match stage {
            Running::Child(mut child) => match child.wait() {
                Ok(status) => {
                    result.code = exit_code(status);
                    result.interrupted |= was_interrupted(status);
                }
                Err(error) => {
                    eprintln!("orbit-shell: {error}");
                    result.code = 1;
                }
            },
            Running::Builtin(writer, code) => {
                let _ = writer.join();
                result.code = code;
            }
            Running::Done { code, exit } => {
                result.code = code;
                result.exit = exit;
            }
        }
    }
    result
}

struct Stage<'a> {
    command: &'a Command,
    last_code: i32,
    piped: bool,
    theme: &'a Theme,
}

impl Stage<'_> {
    fn start(&self, mut streams: Streams) -> Result<Running, String> {
        let expander = Expander {
            last_code: self.last_code,
            lookup: &env_lookup,
        };

        let mut args: Vec<String> = Vec::new();
        for word in &self.command.words {
            // `export NAME=$VALUE` keeps the value whole, like an assignment.
            match word.as_assignment() {
                Some((name, value)) if args.first().is_some_and(|name| name == "export") => {
                    args.push(format!("{name}={}", expander.single(&value)));
                }
                _ => args.extend(expander.fields(word)),
            }
        }

        let name = args.first().map(String::as_str).unwrap_or("");
        let is_builtin = builtins::handles(&args, self.command.needs_sh);
        if !is_builtin && (self.command.needs_sh || SH_COMMANDS.contains(&name)) {
            // `sh` applies the redirects, because they are part of the source.
            return self.start_in_system_shell(streams);
        }

        let assignments: Vec<(&str, String)> = self
            .command
            .assignments
            .iter()
            .map(|(name, value)| (name.as_str(), expander.single(value)))
            .collect();

        // Programs that turn out to need the system shell start over from these.
        let original = streams.try_clone().map_err(|error| error.to_string())?;
        self.redirect(&mut streams, &expander)?;

        if args.is_empty() {
            if !self.piped {
                for (name, value) in assignments {
                    std::env::set_var(name, value);
                }
            }
            return Ok(Running::Done {
                code: 0,
                exit: false,
            });
        }

        if is_builtin {
            return Ok(self.start_builtin(&args, streams));
        }

        let mut process = Process::new(&args[0]);
        process.args(&args[1..]).envs(assignments);
        match streams.attach(&mut process).spawn() {
            Ok(child) => Ok(Running::Child(child)),
            Err(error) if needs_system_shell(&error) => {
                drop(process);
                self.start_in_system_shell(original)
            }
            Err(error) => {
                let (message, code) = match error.kind() {
                    io::ErrorKind::NotFound => (format!("command not found: {}", args[0]), 127),
                    _ => (format!("{}: {error}", args[0]), 126),
                };
                eprintln!("{}", self.theme.warn(&message));
                Ok(Running::Done { code, exit: false })
            }
        }
    }

    fn start_in_system_shell(&self, streams: Streams) -> Result<Running, String> {
        streams
            .attach(&mut system_shell(&self.command.source))
            .spawn()
            .map(Running::Child)
            .map_err(|error| error.to_string())
    }

    fn start_builtin(&self, args: &[String], streams: Streams) -> Running {
        let plain = Theme { color: false };
        let to_screen = matches!(streams.output, Output::Stdout);
        let theme = if to_screen { self.theme } else { &plain };

        let mut out = Vec::new();
        let mut err = Vec::new();
        let result = builtins::run(
            args,
            &mut builtins::Context {
                theme,
                last_code: self.last_code,
                to_screen,
                // Like a subshell, a pipeline stage cannot change the shell itself.
                isolated: self.piped,
                out: &mut out,
                err: &mut err,
            },
        );
        let (code, exit) = match result {
            BuiltinResult::Exit(code) => (code, true),
            BuiltinResult::Continue(code) => (code, false),
        };

        let Streams {
            input,
            output,
            error,
        } = streams;
        drop(input);
        let write = move || {
            // A closed pipe only means the reader finished early.
            let _ = error.write_all(&err);
            let _ = output.write_all(&out);
        };

        if self.piped {
            // The next stage has not started yet, so a full pipe must not block.
            Running::Builtin(thread::spawn(write), code)
        } else {
            write();
            Running::Done { code, exit }
        }
    }

    fn redirect(&self, streams: &mut Streams, expander: &Expander) -> Result<(), String> {
        for redirect in &self.command.redirects {
            let (word, options) = match &redirect.target {
                Target::Duplicate(fd) => {
                    let source = if *fd == 1 {
                        &streams.output
                    } else {
                        &streams.error
                    };
                    let copy = source.try_clone().map_err(|error| error.to_string())?;
                    *streams.slot(redirect.fd) = copy;
                    continue;
                }
                Target::Read(word) => (word, OpenOptions::new().read(true).clone()),
                Target::Write(word) => (
                    word,
                    OpenOptions::new()
                        .write(true)
                        .create(true)
                        .truncate(true)
                        .clone(),
                ),
                Target::Append(word) => {
                    (word, OpenOptions::new().append(true).create(true).clone())
                }
            };

            let paths = expander.fields(word);
            let [path] = paths.as_slice() else {
                return Err("redirect needs exactly one file name".into());
            };
            let file = options
                .open(path)
                .map_err(|error| format!("{path}: {error}"))?;
            if matches!(redirect.target, Target::Read(_)) {
                streams.input = Input::File(file);
            } else {
                *streams.slot(redirect.fd) = Output::File(file);
            }
        }
        Ok(())
    }
}

enum Input {
    Inherit,
    Pipe(PipeReader),
    File(File),
}

enum Output {
    Stdout,
    Stderr,
    Pipe(PipeWriter),
    File(File),
}

impl Output {
    fn try_clone(&self) -> io::Result<Self> {
        Ok(match self {
            Self::Stdout => Self::Stdout,
            Self::Stderr => Self::Stderr,
            Self::Pipe(writer) => Self::Pipe(writer.try_clone()?),
            Self::File(file) => Self::File(file.try_clone()?),
        })
    }

    fn into_stdio(self) -> Stdio {
        match self {
            Self::Stdout => io::stdout().into(),
            Self::Stderr => io::stderr().into(),
            Self::Pipe(writer) => writer.into(),
            Self::File(file) => file.into(),
        }
    }

    fn write_all(self, bytes: &[u8]) -> io::Result<()> {
        match self {
            Self::Stdout => {
                let mut stdout = io::stdout().lock();
                stdout.write_all(bytes)?;
                stdout.flush()
            }
            Self::Stderr => io::stderr().write_all(bytes),
            Self::Pipe(mut writer) => writer.write_all(bytes),
            Self::File(mut file) => file.write_all(bytes),
        }
    }
}

struct Streams {
    input: Input,
    output: Output,
    error: Output,
}

impl Streams {
    fn slot(&mut self, fd: u8) -> &mut Output {
        if fd == 1 {
            &mut self.output
        } else {
            &mut self.error
        }
    }

    fn try_clone(&self) -> io::Result<Self> {
        Ok(Self {
            input: match &self.input {
                Input::Inherit => Input::Inherit,
                Input::Pipe(reader) => Input::Pipe(reader.try_clone()?),
                Input::File(file) => Input::File(file.try_clone()?),
            },
            output: self.output.try_clone()?,
            error: self.error.try_clone()?,
        })
    }

    fn attach(self, process: &mut Process) -> &mut Process {
        process
            .stdin(match self.input {
                Input::Inherit => Stdio::inherit(),
                Input::Pipe(reader) => reader.into(),
                Input::File(file) => file.into(),
            })
            .stdout(self.output.into_stdio())
            .stderr(self.error.into_stdio())
    }
}

fn system_shell(script: &str) -> Process {
    let (shell, flag) = if cfg!(windows) {
        ("cmd", "/C")
    } else {
        ("sh", "-c")
    };
    let mut process = Process::new(shell);
    process.args([flag, script]);
    process
}

/// On Windows, `dir`, `echo` and `.cmd` scripts only run through `cmd`. On Unix,
/// a script without a `#!` line cannot be started directly.
fn needs_system_shell(error: &io::Error) -> bool {
    const ENOEXEC: i32 = 8;
    if cfg!(windows) {
        error.kind() == io::ErrorKind::NotFound
    } else {
        error.raw_os_error() == Some(ENOEXEC)
    }
}

#[cfg(unix)]
fn exit_code(status: ExitStatus) -> i32 {
    use std::os::unix::process::ExitStatusExt;
    status
        .code()
        .unwrap_or_else(|| 128 + status.signal().unwrap_or(0))
}

#[cfg(not(unix))]
fn exit_code(status: ExitStatus) -> i32 {
    status.code().unwrap_or(1)
}

#[cfg(unix)]
fn was_interrupted(status: ExitStatus) -> bool {
    use std::os::unix::process::ExitStatusExt;
    const SIGINT: i32 = 2;
    status.signal() == Some(SIGINT)
}

#[cfg(not(unix))]
fn was_interrupted(status: ExitStatus) -> bool {
    const STATUS_CONTROL_C_EXIT: u32 = 0xC000_013A;
    status.code() == Some(STATUS_CONTROL_C_EXIT as i32)
}
