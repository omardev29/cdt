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
