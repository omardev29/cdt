//! Fallible console output for C∆.

use std::{fmt, io, io::Write};

/// Writes a value to standard output, optionally followed by LF.
pub fn write_stdout(value: impl fmt::Display, newline: bool) -> io::Result<()> {
    write_to(&mut io::stdout().lock(), value, newline)
}

/// Writes a value to standard error, optionally followed by LF.
pub fn write_stderr(value: impl fmt::Display, newline: bool) -> io::Result<()> {
    write_to(&mut io::stderr().lock(), value, newline)
}

fn write_to(writer: &mut impl Write, value: impl fmt::Display, newline: bool) -> io::Result<()> {
    write!(writer, "{value}")?;
    if newline {
        writer.write_all(b"\n")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct IoError(pub io::ErrorKind);

impl fmt::Display for IoError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(out)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InputError {
    Prompt(IoError),
    Read(IoError),
    End,
    Malformed,
}

impl fmt::Display for InputError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Prompt(error) => write!(out, "cannot write the input prompt: {error}"),
            Self::Read(error) => write!(out, "cannot read input: {error}"),
            Self::End => out.write_str("end of input"),
            Self::Malformed => out.write_str("input does not match the requested type"),
        }
    }
}

pub trait Input: Sized {
    fn parse_line(line: String) -> Result<Self, InputError>;
}
impl Input for String {
    fn parse_line(line: String) -> Result<Self, InputError> {
        Ok(line)
    }
}
impl Input for bool {
    fn parse_line(line: String) -> Result<Self, InputError> {
        line.trim().parse().map_err(|_| InputError::Malformed)
    }
}
macro_rules! integer_input {
    ($($kind:ty),*) => { $(impl Input for $kind {
        fn parse_line(line: String) -> Result<Self, InputError> {
            line.trim().parse().map_err(|_| InputError::Malformed)
        }
    })* };
}
integer_input!(i8, i16, i32, i64, u8, u16, u32, u64, usize);
impl Input for f64 {
    fn parse_line(line: String) -> Result<Self, InputError> {
        crate::text::parse_float(&line).map_err(|_| InputError::Malformed)
    }
}
impl Input for f32 {
    fn parse_line(line: String) -> Result<Self, InputError> {
        let value: f32 = line.trim().parse().map_err(|_| InputError::Malformed)?;
        if value.is_finite() {
            Ok(value)
        } else {
            Err(InputError::Malformed)
        }
    }
}

pub fn input<T: Input>(prompt: &str) -> Result<T, InputError> {
    {
        let mut stdout = io::stdout().lock();
        stdout
            .write_all(prompt.as_bytes())
            .and_then(|()| stdout.flush())
            .map_err(|error| InputError::Prompt(IoError(error.kind())))?;
    }
    let mut line = String::new();
    if io::stdin()
        .read_line(&mut line)
        .map_err(|error| InputError::Read(IoError(error.kind())))?
        == 0
    {
        return Err(InputError::End);
    }
    if line.ends_with('\n') {
        line.pop();
        if line.ends_with('\r') {
            line.pop();
        }
    }
    T::parse_line(line)
}
