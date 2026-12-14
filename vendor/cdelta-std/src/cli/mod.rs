//! Argument parsing for typed C∆ entry points.

use std::{
    ffi::OsString,
    fmt,
    io::{self, Write},
    str::FromStr,
};

pub struct Parameter {
    pub name: &'static str,
    pub option: bool,
    pub flag: bool,
    pub kind: &'static str,
}

pub enum Invocation {
    Run(Vec<Option<String>>),
    Help,
}

#[derive(Debug, Eq, PartialEq)]
pub struct CliError(String);

impl fmt::Display for CliError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(&self.0)
    }
}

pub fn arguments(parameters: &[Parameter]) -> Result<Invocation, CliError> {
    parse(std::env::args_os().skip(1), parameters)
}

fn parse(
    arguments: impl IntoIterator<Item = OsString>,
    parameters: &[Parameter],
) -> Result<Invocation, CliError> {
    let utf8 = |arg: OsString| {
        arg.into_string()
            .map_err(|_| CliError("arguments must be UTF-8".into()))
    };
    let mut args = arguments.into_iter().map(utf8);
    let mut positional = parameters
        .iter()
        .enumerate()
        .filter(|(_, param)| !param.option);
    let mut values = vec![None; parameters.len()];
    let mut options = true;
    while let Some(argument) = args.next().transpose()? {
        if options && argument == "--" {
            options = false;
            continue;
        }
        if options && matches!(argument.as_str(), "-h" | "--help") {
            return Ok(Invocation::Help);
        }
        if let Some(long) = options.then(|| argument.strip_prefix("--")).flatten() {
            let (name, value) = long
                .split_once('=')
                .map_or((long, None), |(name, value)| (name, Some(value)));
            let (index, parameter) = parameters
                .iter()
                .enumerate()
                .find(|(_, param)| param.option && param.name == name)
                .ok_or_else(|| CliError(format!("unknown option '--{name}'")))?;
            if values[index].is_some() {
                return Err(CliError(format!(
                    "option '--{name}' was provided more than once"
                )));
            }
            values[index] = Some(match value {
                Some(value) => value.to_owned(),
                None if parameter.flag => "true".into(),
                None => args
                    .next()
                    .transpose()?
                    .filter(|value| !value.starts_with("--") && value != "-h")
                    .ok_or_else(|| CliError(format!("option '--{name}' needs a value")))?,
            });
        } else {
            let (index, _) = positional
                .next()
                .ok_or_else(|| CliError(format!("unexpected argument '{argument}'")))?;
            values[index] = Some(argument);
        }
    }
    if let Some((_, missing)) = positional.next() {
        return Err(CliError(format!("missing argument '{}'", missing.name)));
    }
    Ok(Invocation::Run(values))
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

fn invalid(name: &str, kind: &str) -> CliError {
    CliError(format!("invalid value for '{name}' (expected {kind})"))
}

pub fn help(parameters: &[Parameter]) {
    let label = std::env::args_os()
        .next()
        .unwrap_or_else(|| "program".into());
    let label = std::path::Path::new(&label)
        .file_name()
        .unwrap_or(&label)
        .to_string_lossy();
    let mut out = io::stdout().lock();
    let _ = write!(out, "Usage: {label}");
    for param in parameters.iter().filter(|param| !param.option) {
        let _ = write!(out, " <{}:{}>", param.name, param.kind);
    }
    for param in parameters.iter().filter(|param| param.option) {
        if param.flag {
            let _ = write!(out, " [--{}]", param.name);
        } else {
            let _ = write!(out, " [--{} <{}>]", param.name, param.kind);
        }
    }
    let _ = writeln!(out, " [-h|--help]");
}

pub fn report(error: impl fmt::Display) {
    let _ = writeln!(io::stderr().lock(), "{error}");
}

#[cfg(test)]
mod tests {
    use super::*;

    const PARAMS: &[Parameter] = &[
        Parameter {
            name: "name",
            option: false,
            flag: false,
            kind: "str",
        },
        Parameter {
            name: "count",
            option: true,
            flag: false,
            kind: "int",
        },
        Parameter {
            name: "loud",
            option: true,
            flag: true,
            kind: "bool",
        },
    ];

    #[test]
    fn supports_short_help_and_argument_separator() {
        assert!(matches!(
            parse(["-h"].map(Into::into), PARAMS),
            Ok(Invocation::Help)
        ));
        let Ok(Invocation::Run(args)) = parse(
            ["--loud=false", "--count=3", "--", "--help"].map(Into::into),
            PARAMS,
        ) else {
            panic!("expected an invocation")
        };
        assert_eq!(
            args,
            [
                Some("--help".into()),
                Some("3".into()),
                Some("false".into())
            ]
        );
    }

    #[test]
    fn checks_missing_and_duplicate_arguments() {
        for args in [
            &["--count"][..],
            &["--count=3", "--count=4", "ok"],
            &["--other", "ok"],
            &[],
        ] {
            assert!(parse(args.iter().map(OsString::from), PARAMS).is_err());
        }
        assert!(parse_f64("value", "float", "NaN").is_err());
        assert!(parse_value::<u8>("count", "u8", "256").is_err());
    }
}
