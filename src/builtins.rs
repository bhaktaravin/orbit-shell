use std::env;

pub enum BuiltinResult {
    Continue,
    Exit,
    NotBuiltin,
}

pub fn handle_builtin(input: &str) -> BuiltinResult {
    let parts: Vec<&str> = input.split_whitespace().collect();

    if parts.is_empty() {
        return BuiltinResult::Continue;
    }

    match parts[0] {
        "exit" => BuiltinResult::Exit,

        "cd" => {
            if parts.len() > 1 {
                let path = parts[1];

                if let Err(e) = env::set_current_dir(path) {
                    println!("cd error: {}", e);
                }
            } else {
                println!("cd: missing path");
            }

            BuiltinResult::Continue
        }

        "help" => {
            println!("Built-in commands:");
            println!("  cd <dir>");
            println!("  exit");
            println!("  help");
            println!("  clear");

            BuiltinResult::Continue
        }

        "clear" => {
            // Windows clear
            print!("\x1B[2J\x1B[1;1H");
            BuiltinResult::Continue
        }

        _ => BuiltinResult::NotBuiltin,
    }
}