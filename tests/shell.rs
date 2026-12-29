//! Runs the real binary on scripted input.
#![cfg(unix)]

use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

/// Runs `script` in a fresh directory and returns stdout after the banner,
/// plus the exit code.
fn orbit(name: &str, script: &str) -> (String, i32) {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("my dir")).unwrap();
    fs::write(dir.join("a.txt"), "one\ntwo\n").unwrap();
    fs::write(dir.join("b.txt"), "three\n").unwrap();

    let mut child = Command::new(env!("CARGO_BIN_EXE_orbit-shell"))
        .current_dir(&dir)
        .env("NO_COLOR", "1")
        .env("ORBIT_HISTORY", dir.join(".history"))
        .env("ORBIT_FLIGHTLOG", dir.join(".flightlog"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let script = format!("echo START\n{script}\n");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(script.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    let (_, stdout) = stdout.split_once("START\n").unwrap();
    (stdout.to_string(), output.status.code().unwrap())
}

#[test]
fn state_changes_survive_chains() {
    let (out, _) = orbit(
        "state",
        "cd 'my dir' && export X=$(echo hi there); Y=2\n\
         echo \"$X\" $Y; basename \"$PWD\"\nsh -c 'echo $X'\nunset X && echo \"[$X]\"",
    );
    assert_eq!(out, "hi there 2\nmy dir\nhi there\n[]\n");
}

#[test]
fn connectors_follow_exit_codes() {
    let (out, _) = orbit(
        "connectors",
        "true || echo no\nfalse && echo no; echo $?\nfalse || echo yes\nno-such-program; echo $?",
    );
    assert_eq!(out, "1\nyes\n127\n");
}

#[test]
fn redirects_apply_in_order() {
    let (out, _) = orbit(
        "redirects",
        "echo x > out; echo y >> out; cat < out\n\
         sh -c 'echo e >&2; echo o' > both 2>&1; cat both\nls > list; cat list\ncat < missing; echo $?",
    );
    assert_eq!(
        out,
        "x\ny\ne\no\na.txt\nb.txt\nboth\nlist\nmy dir\nout\n1\n"
    );
}

#[test]
fn builtins_work_in_pipelines() {
    let (out, _) = orbit(
        "pipelines",
        "ls | wc -l | tr -d ' '\ncd / | true; basename \"$PWD\"",
    );
    assert_eq!(
        out,
        "∿ ls -> wc -l -> tr -d ' '\n3\n∿ cd / -> true\npipelines\n"
    );
}

#[test]
fn exit_returns_its_code() {
    assert_eq!(orbit("exit", "exit 3\necho no"), (String::new(), 3));
    assert_eq!(orbit("exit-last", "false\nexit").1, 1);
    assert_eq!(orbit("exit-piped", "exit 3 | cat\necho still").1, 0);
}
