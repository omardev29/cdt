mod options;

use std::{env, process::ExitCode};

use crate::driver;

pub fn run() -> ExitCode {
    match options::parse(env::args_os().skip(1)) {
        Ok(options::Action::Help) => {
            println!("{}", options::HELP);
            ExitCode::SUCCESS
        }
        Ok(options::Action::Version) => {
            println!("cdt {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Ok(options::Action::Compile(options)) => match driver::compile(&options) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("{error}");
                ExitCode::FAILURE
            }
        },
        Err(message) => {
            eprintln!("cdt: {message}\nUse --help for usage.");
            ExitCode::from(2)
        }
    }
}

pub use options::{Mode, Options, native_linux_target};
