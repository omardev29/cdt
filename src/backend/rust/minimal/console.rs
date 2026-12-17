use crate::platform::{os, sync::OnceLock};
use alloc::{string::String, vec::Vec};
use core::{
    cell::RefCell,
    fmt::{self, Write as _},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct IoError(pub i32);

impl IoError {
    pub fn kind(self) -> i32 {
        self.0
    }
}

impl fmt::Display for IoError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            4 => out.write_str("interrupted"),
            9 => out.write_str("bad file descriptor"),
            22 => out.write_str("invalid argument"),
            28 => out.write_str("no space left on device"),
            32 => out.write_str("broken pipe"),
            84 => out.write_str("invalid UTF-8 input"),
            code => write!(out, "operating system I/O error {code}"),
        }
    }
}

pub fn write_all(fd: i32, mut bytes: &[u8]) -> Result<(), IoError> {
    while !bytes.is_empty() {
        match os::write(fd, bytes) {
            Ok(0) => return Err(IoError(5)),
            Ok(written) => bytes = &bytes[written..],
            Err(4) => continue,
            Err(error) => return Err(IoError(error)),
        }
    }
    Ok(())
}

pub fn literal(fd: i32, bytes: &[u8]) -> Result<(), IoError> {
    flush();
    write_all(fd, bytes)
}

struct Buffer {
    bytes: [u8; 4096],
    len: usize,
}

impl Buffer {
    const fn new() -> Self {
        Self {
            bytes: [0; 4096],
            len: 0,
        }
    }
}

pub fn flush() {
    if let Some(output) = OUTPUT_CELL.get() {
        let mut output = output.borrow_mut();
        let _ = write_all(1, &output.bytes[..output.len]);
        output.len = 0;
    }
}

static OUTPUT_CELL: OnceLock<RefCell<Buffer>> = OnceLock::new();

pub fn deferred(bytes: &[u8]) -> Result<(), IoError> {
    if OUTPUT_CELL.get().is_none() {
        let _ = OUTPUT_CELL.set(RefCell::new(Buffer::new()));
    }
    let mut buffer = OUTPUT_CELL.get().unwrap().borrow_mut();
    let start = buffer.len;
    if bytes.len() > buffer.bytes.len() - start {
        let result = write_all(1, &buffer.bytes[..start]);
        buffer.len = 0;
        result?;
        if bytes.len() >= buffer.bytes.len() {
            return write_all(1, bytes);
        }
    }
    let start = buffer.len;
    let end = start + bytes.len();
    buffer.bytes[start..end].copy_from_slice(bytes);
    buffer.len = end;
    Ok(())
}

struct Writer {
    fd: i32,
    bytes: [u8; 256],
    len: usize,
    defer: bool,
    error: Option<IoError>,
}

impl Writer {
    fn send(&mut self, bytes: &[u8]) -> fmt::Result {
        let result = if self.defer {
            deferred(bytes)
        } else {
            write_all(self.fd, bytes)
        };
        result.map_err(|error| {
            self.error = Some(error);
            fmt::Error
        })
    }

    fn drain(&mut self) -> fmt::Result {
        let result = if self.defer {
            deferred(&self.bytes[..self.len])
        } else {
            write_all(self.fd, &self.bytes[..self.len])
        };
        self.len = 0;
        result.map_err(|error| {
            self.error = Some(error);
            fmt::Error
        })
    }
}

impl fmt::Write for Writer {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        let bytes = text.as_bytes();
        if bytes.len() > self.bytes.len() - self.len {
            self.drain()?;
        }
        if bytes.len() >= self.bytes.len() {
            return self.send(bytes);
        }
        let end = self.len + bytes.len();
        self.bytes[self.len..end].copy_from_slice(bytes);
        self.len = end;
        Ok(())
    }
}

fn format_value(
    fd: i32,
    value: impl fmt::Display,
    newline: bool,
    defer: bool,
) -> Result<(), IoError> {
    if !defer {
        flush();
    }
    let mut writer = Writer {
        fd,
        bytes: [0; 256],
        len: 0,
        defer,
        error: None,
    };
    let written = write!(writer, "{value}")
        .and_then(|()| {
            if newline {
                writer.write_str("\n")
            } else {
                Ok(())
            }
        })
        .and_then(|()| writer.drain());
    written.map_err(|_| writer.error.unwrap_or(IoError(5)))
}

pub fn write_stdout(value: impl fmt::Display, newline: bool) -> Result<(), IoError> {
    format_value(1, value, newline, false)
}
pub fn write_stderr(value: impl fmt::Display, newline: bool) -> Result<(), IoError> {
    format_value(2, value, newline, false)
}
pub fn buffer_stdout(value: impl fmt::Display, newline: bool) -> Result<(), IoError> {
    format_value(1, value, newline, true)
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

struct Reader {
    bytes: [u8; 4096],
    cursor: usize,
    end: usize,
}

pub trait Input: Sized {
    fn parse(line: String) -> Result<Self, InputError>;
}
impl Input for String {
    fn parse(line: String) -> Result<Self, InputError> {
        Ok(line)
    }
}
macro_rules! input_types {
    ($($kind:ty),*) => { $(impl Input for $kind {
        fn parse(line: String) -> Result<Self, InputError> {
            line.trim().parse().map_err(|_| InputError::Malformed)
        }
    })* };
}
input_types!(bool, i8, i16, i32, i64, u8, u16, u32, u64, usize);
macro_rules! float_input {
    ($($kind:ty),*) => { $(impl Input for $kind {
        fn parse(line: String) -> Result<Self, InputError> {
            let value: Self = line.trim().parse().map_err(|_| InputError::Malformed)?;
            value.is_finite().then_some(value).ok_or(InputError::Malformed)
        }
    })* };
}
float_input!(f32, f64);

pub fn input<T: Input>(prompt: &str) -> Result<T, InputError> {
    literal(1, prompt.as_bytes()).map_err(InputError::Prompt)?;
    static READER: OnceLock<RefCell<Reader>> = OnceLock::new();
    if READER.get().is_none() {
        let _ = READER.set(RefCell::new(Reader {
            bytes: [0; 4096],
            cursor: 0,
            end: 0,
        }));
    }
    let mut reader = READER.get().unwrap().borrow_mut();
    let mut line = Vec::new();
    loop {
        if reader.cursor == reader.end {
            reader.end = match os::read(&mut reader.bytes) {
                Ok(count) => count,
                Err(4) => continue,
                Err(error) => return Err(InputError::Read(IoError(error))),
            };
            reader.cursor = 0;
            if reader.end == 0 {
                if line.is_empty() {
                    return Err(InputError::End);
                }
                break;
            }
        }
        let tail = &reader.bytes[reader.cursor..reader.end];
        if let Some(end) = tail.iter().position(|byte| *byte == b'\n') {
            line.extend_from_slice(&tail[..end]);
            reader.cursor += end + 1;
            if line.last() == Some(&b'\r') {
                line.pop();
            }
            break;
        }
        line.extend_from_slice(tail);
        reader.cursor = reader.end;
    }
    T::parse(String::from_utf8(line).map_err(|_| InputError::Read(IoError(84)))?)
}

pub mod io {
    pub use core::fmt::Write;
    pub struct Stderr;
    pub fn stderr() -> Stderr {
        super::flush();
        Stderr
    }
    impl Stderr {
        pub fn lock(self) -> Self {
            self
        }
    }
    impl Write for Stderr {
        fn write_str(&mut self, text: &str) -> core::fmt::Result {
            super::write_all(2, text.as_bytes()).map_err(|_| core::fmt::Error)
        }
    }
}
