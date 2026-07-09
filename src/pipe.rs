use std::io;
use std::process::{Command, ExitStatus, Stdio};

pub fn run_pipeline(stages: &[String]) -> io::Result<i32> {
    if stages.is_empty() {
        return Ok(0);
    }

    if stages.len() == 1 {
        return run_stage(&stages[0], Stdio::inherit(), Stdio::inherit());
    }

    let mut children = Vec::new();
    let mut previous_stdout = None;

    for (index, stage) in stages.iter().enumerate() {
        let is_last = index == stages.len() - 1;
        let stdin = if index == 0 {
            Stdio::inherit()
        } else {
            Stdio::from(previous_stdout.take().expect("pipe missing stdout"))
        };
        let stdout = if is_last {
            Stdio::inherit()
        } else {
            Stdio::piped()
        };

        let mut child = spawn_stage(stage, stdin, stdout)?;
        if !is_last {
            previous_stdout = child.stdout.take();
        }
        children.push(child);
    }

    let mut last_code = 0;
    for mut child in children {
        let status = child.wait()?;
        last_code = exit_code(status);
    }

    Ok(last_code)
}

fn run_stage(stage: &str, stdin: Stdio, stdout: Stdio) -> io::Result<i32> {
    let mut child = spawn_stage(stage, stdin, stdout)?;
    let status = child.wait()?;
    Ok(exit_code(status))
}

fn exit_code(status: ExitStatus) -> i32 {
    status.code().unwrap_or(1)
}

fn spawn_stage(stage: &str, stdin: Stdio, stdout: Stdio) -> io::Result<std::process::Child> {
    let mut command = if cfg!(windows) {
        let mut cmd = Command::new("cmd");
        cmd.args(["/C", stage]);
        cmd
    } else {
        let mut cmd = Command::new("sh");
        cmd.args(["-c", stage]);
        cmd
    };

    command.stdin(stdin);
    command.stdout(stdout);
    command.stderr(Stdio::inherit());
    command.spawn()
}
