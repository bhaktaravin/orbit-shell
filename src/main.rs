mod builtins;
mod completion;
mod expand;
mod parser;
mod pipe;
mod shell;
mod style;

fn main() {
    match shell::run() {
        Ok(code) => std::process::exit(code),
        Err(error) => {
            eprintln!("orbit-shell: {error}");
            std::process::exit(1);
        }
    }
}
