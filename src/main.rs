#![forbid(unsafe_code)]

mod backend;
mod cli;
mod diagnostics;
mod driver;
mod semantics;
mod stdlib;
mod syntax;

fn main() -> std::process::ExitCode {
    cli::run()
}
