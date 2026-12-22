#![forbid(unsafe_code)]

mod analysis;
mod backend;
mod cli;
mod config;
mod diagnostics;
mod driver;
mod interop;
mod ir;
mod optimize;
mod packages;
mod semantics;
mod stdlib;
mod syntax;
mod verification;

fn main() -> std::process::ExitCode {
    cli::run()
}
