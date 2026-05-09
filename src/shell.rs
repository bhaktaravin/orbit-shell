use std::io::{self, Write};
use std::process::Command;

use crate::builtins::{BuiltinResult, handle_builtin};

pub fn run() {
    println!("Orbit Shell v0.2");
    println!("Type 'help' for commands\n");

    loop {
        print_prompt();

        let input = read_input();

        if input.is_empty() {
            continue;
        }

        // check builtins first
        match handle_builtin(&input) {
            BuiltinResult::Exit => break,
            BuiltinResult::Continue => continue,
            BuiltinResult::NotBuiltin => {}
        }

        run_command(&input);
    }
}

fn print_prompt() {
    print!("orbit> ");
    io::stdout().flush().unwrap();
}

fn read_input() -> String {
    let mut input = String::new();

    io::stdin().read_line(&mut input).unwrap();

    input.trim().to_string()
}

fn run_command(input: &str) {
    match spawn_system_shell(input) {
        Ok(mut child) => {
            if let Err(e) = child.wait() {
                println!("Error: {}", e);
            }
        }
        Err(e) => {
            println!("Error: {}", e);
        }
    }
}

#[cfg(windows)]
fn spawn_system_shell(input: &str) -> std::io::Result<std::process::Child> {
    Command::new("cmd").args(["/C", input]).spawn()
}

#[cfg(not(windows))]
fn spawn_system_shell(input: &str) -> std::io::Result<std::process::Child> {
    Command::new("/bin/sh").args(["-c", input]).spawn()
}
