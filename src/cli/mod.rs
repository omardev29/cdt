mod commands;
mod options;

pub use commands::{Create, Install};

use std::{env, process::ExitCode};

use crate::driver;

pub fn run() -> ExitCode {
    let mut args = env::args_os().skip(1).peekable();
    let command = args.peek().and_then(|arg| arg.to_str());
    if command == Some("create") {
        args.next();
        return match commands::create(args) {
            Ok(command) => outcome(driver::create(&command)),
            Err(error) => usage_error(&error),
        };
    }
    if let Some(command @ ("add" | "vendor")) = command {
        let vendor = command == "vendor";
        args.next();
        let mut arguments: Vec<_> = args.collect();
        if let Some(index) = arguments.iter().position(|arg| arg == "--rust") {
            if vendor {
                return usage_error("use Cargo vendor for Rust dependencies");
            }
            arguments.remove(index);
            return outcome(crate::interop::add(arguments));
        }
        let args = arguments.into_iter();
        return match commands::install(vendor, args) {
            Ok(command) => outcome(crate::packages::install(&command)),
            Err(error) => usage_error(&error),
        };
    }
    match options::parse(args) {
        Ok(options::Action::Help) => {
            println!("{}", options::HELP);
            ExitCode::SUCCESS
        }
        Ok(options::Action::Version) => {
            println!("cdt {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Ok(options::Action::Compile(options)) => outcome(driver::compile(&options)),
        Err(message) => usage_error(&message),
    }
}

fn outcome(result: Result<(), String>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn usage_error(message: &str) -> ExitCode {
    eprintln!("cdt: {message}\nUse --help for usage.");
    ExitCode::from(2)
}

pub use options::{Mode, Options, Runtime, native_linux_target};
