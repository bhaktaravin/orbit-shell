use std::io::{self, Write};
use std::process::Command;

use crate::builtins::{handle_builtin, BuiltinResult};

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
    let result = Command::new("cmd")
        .args(["/C", input])
        .spawn();

    match result {
        Ok(mut child) => {
            child.wait().unwrap();
        }
        Err(e) => {
            println!("Error: {}", e);
        }
    }
}