mod builtins;
mod completion;
mod config;
mod parser;
mod pipe;
mod shell;
mod style;

fn main() {
    if let Err(error) = shell::run() {
        eprintln!("orbit-shell: {error}");
        std::process::exit(1);
    }
}
