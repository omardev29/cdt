//! Argument parsing for typed C∆ entry points.

mod config;

use std::{
    env,
    ffi::OsString,
    fmt, fs,
    io::{self, Write},
    str::FromStr,
};

pub struct Parameter {
    pub name: &'static str,
    pub option: bool,
    pub flag: bool,
    pub repeat: bool,
    pub kind: &'static str,
    pub short: Option<char>,
    pub help: &'static str,
    pub env: &'static str,
}

pub struct Command {
    pub name: &'static str,
    pub help: &'static str,
    pub parameters: &'static [Parameter],
}

pub enum Invocation {
    Run(usize, Vec<Vec<String>>),
    Help(Option<usize>),
}

#[derive(Debug, Eq, PartialEq)]
pub struct CliError(String);

impl fmt::Display for CliError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(&self.0)
    }
}

pub fn arguments(commands: &[Command]) -> Result<Invocation, CliError> {
    parse(env::args_os().skip(1), commands, env_value)
}

fn env_value(name: &str) -> Result<Option<String>, CliError> {
    env::var_os(name)
        .map(|value| {
            value
                .into_string()
                .map_err(|_| error(format!("environment variable '{name}' must be UTF-8")))
        })
        .transpose()
}

fn error(message: impl Into<String>) -> CliError {
    CliError(message.into())
}

fn parse(
    arguments: impl IntoIterator<Item = OsString>,
    commands: &[Command],
    environment: impl Fn(&str) -> Result<Option<String>, CliError>,
) -> Result<Invocation, CliError> {
    let utf8 = |arg: OsString| {
        arg.into_string()
            .map_err(|_| error("arguments must be UTF-8"))
    };
    let mut args = arguments.into_iter().map(utf8);
    let mut config_path = None;
    let command = if commands.len() == 1 && commands[0].name.is_empty() {
        0
    } else {
        loop {
            let Some(name) = args.next().transpose()? else {
                if config_path.is_none() {
                    return Ok(Invocation::Help(None));
                }
                return Err(error("expected a command"));
            };
            if matches!(name.as_str(), "-h" | "--help") {
                return Ok(Invocation::Help(None));
            }
            if read_config_option(&name, &mut args, &mut config_path)? {
                continue;
            }
            break commands
                .iter()
                .position(|command| command.name == name)
                .ok_or_else(|| error(format!("unknown command '{name}'")))?;
        }
    };
    let parameters = commands[command].parameters;
    let mut positional = parameters
        .iter()
        .enumerate()
        .filter(|(_, param)| !param.option);
    let mut values = vec![Vec::new(); parameters.len()];
    let mut options = true;
    while let Some(argument) = args.next().transpose()? {
        if options && argument == "--" {
            options = false;
            continue;
        }
        if options && matches!(argument.as_str(), "-h" | "--help") {
            return Ok(Invocation::Help(Some(command)));
        }
        if options && read_config_option(&argument, &mut args, &mut config_path)? {
            continue;
        }
        if let Some((index, parameter, value)) = options
            .then(|| option(&argument, parameters))
            .transpose()?
            .flatten()
        {
            if !parameter.repeat && !values[index].is_empty() {
                return Err(error(format!(
                    "option '--{}' was provided more than once",
                    parameter.name
                )));
            }
            values[index].push(match value {
                Some(value) => value.to_owned(),
                None if parameter.flag => "true".into(),
                None => next_value(&mut args, parameter.name)?,
            });
        } else {
            let (index, _) = positional
                .next()
                .ok_or_else(|| error(format!("unexpected argument '{argument}'")))?;
            values[index].push(argument);
        }
    }
    if let Some((_, missing)) = positional.next() {
        return Err(error(format!("missing argument '{}'", missing.name)));
    }
    let file = match config_path {
        Some(path) => {
            let text = fs::read_to_string(&path)
                .map_err(|cause| error(format!("cannot read config '{path}': {cause}")))?;
            config::parse(&text, commands, command)?
        }
        None => vec![Vec::new(); parameters.len()],
    };
    for ((value, parameter), file) in values.iter_mut().zip(parameters).zip(file) {
        if !value.is_empty() {
            continue;
        }
        if !parameter.env.is_empty()
            && let Some(input) = environment(parameter.env)?
        {
            if parameter.repeat {
                value.extend(input.split(',').map(|item| item.trim().into()));
            } else {
                value.push(input);
            }
        } else {
            *value = file;
        }
    }
    Ok(Invocation::Run(command, values))
}

fn read_config_option(
    argument: &str,
    args: &mut impl Iterator<Item = Result<String, CliError>>,
    config: &mut Option<String>,
) -> Result<bool, CliError> {
    let value = if argument == "--config" {
        next_value(args, "config")?
    } else if let Some(value) = argument.strip_prefix("--config=") {
        value.into()
    } else {
        return Ok(false);
    };
    if config.replace(value).is_some() {
        return Err(error("option '--config' was provided more than once"));
    }
    Ok(true)
}

fn option<'a, 'b>(
    argument: &'a str,
    parameters: &'b [Parameter],
) -> Result<Option<(usize, &'b Parameter, Option<&'a str>)>, CliError> {
    let (name, value) = argument
        .split_once('=')
        .map_or((argument, None), |(name, value)| (name, Some(value)));
    let found = if let Some(long) = name.strip_prefix("--") {
        parameters
            .iter()
            .enumerate()
            .find(|(_, param)| param.option && param.name == long)
    } else if let Some(short) = name.strip_prefix('-') {
        match short.chars().next() {
            Some(ch) if ch.is_ascii_alphabetic() => parameters
                .iter()
                .enumerate()
                .find(|(_, param)| param.option && short.len() == 1 && param.short == Some(ch)),
            _ => return Ok(None),
        }
    } else {
        return Ok(None);
    };
    found
        .map(|(index, param)| Some((index, param, value)))
        .ok_or_else(|| error(format!("unknown option '{name}'")))
}

fn next_value(
    args: &mut impl Iterator<Item = Result<String, CliError>>,
    name: &str,
) -> Result<String, CliError> {
    args.next()
        .transpose()?
        .filter(|value| !value.starts_with("--") && value != "-h")
        .ok_or_else(|| error(format!("option '--{name}' needs a value")))
}

pub fn parse_value<T: FromStr>(name: &str, kind: &str, value: &str) -> Result<T, CliError> {
    value.parse().map_err(|_| invalid(name, kind))
}

pub fn parse_f64(name: &str, kind: &str, value: &str) -> Result<f64, CliError> {
    finite(
        name,
        kind,
        parse_value::<f64>(name, kind, value)?,
        f64::is_finite,
    )
}

pub fn parse_f32(name: &str, kind: &str, value: &str) -> Result<f32, CliError> {
    finite(
        name,
        kind,
        parse_value::<f32>(name, kind, value)?,
        f32::is_finite,
    )
}

fn finite<T: Copy>(
    name: &str,
    kind: &str,
    value: T,
    is_finite: impl FnOnce(T) -> bool,
) -> Result<T, CliError> {
    if is_finite(value) {
        Ok(value)
    } else {
        Err(invalid(name, kind))
    }
}

pub fn invalid(name: &str, kind: &str) -> CliError {
    error(format!("invalid value for '{name}' (expected {kind})"))
}

pub fn help(commands: &[Command], selected: Option<usize>) {
    let label = env::args_os().next().unwrap_or_else(|| "program".into());
    let label = std::path::Path::new(&label)
        .file_name()
        .unwrap_or(&label)
        .to_string_lossy();
    let mut out = io::stdout().lock();
    let _ = write!(out, "Usage: {label}");
    if let Some(index) = selected {
        let command = &commands[index];
        if !command.name.is_empty() {
            let _ = write!(out, " {}", command.name);
        }
        for param in command.parameters.iter().filter(|param| !param.option) {
            let _ = write!(out, " <{}:{}>", param.name, param.kind);
        }
        for param in command.parameters.iter().filter(|param| param.option) {
            let _ = write!(out, " [--{}", param.name);
            if !param.flag {
                let _ = write!(out, " <{}>", param.kind);
            }
            let _ = write!(out, "]{}", if param.repeat { "..." } else { "" });
        }
        let _ = writeln!(out, " [--config <file>] [-h|--help]");
        if !command.help.is_empty() {
            let _ = writeln!(out, "\n{}", command.help);
        }
        for param in command.parameters.iter().filter(|param| {
            param.short.is_some() || !param.help.is_empty() || !param.env.is_empty()
        }) {
            let _ = write!(out, "  ");
            if let Some(short) = param.short {
                let _ = write!(out, "-{short}, ");
            }
            let _ = write!(out, "--{}  {}", param.name, param.help);
            if !param.env.is_empty() {
                let _ = write!(out, " (env: {})", param.env);
            }
            let _ = writeln!(out);
        }
    } else {
        let _ = writeln!(out, " [--config <file>] <command> [-h|--help]\n\nCommands:");
        for command in commands {
            let _ = writeln!(out, "  {}  {}", command.name, command.help);
        }
    }
}

pub fn report(error: impl fmt::Display) {
    let _ = writeln!(io::stderr().lock(), "{error}");
}

#[cfg(test)]
mod tests;
