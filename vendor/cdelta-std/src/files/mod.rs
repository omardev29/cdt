use std::{
    fmt,
    fs::{self, OpenOptions},
    io::{self, Read, Write},
    path::Path,
};

pub use std::fs::File;
pub use std::path::PathBuf;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FileError {
    System(io::ErrorKind),
    InvalidUtf8,
    InvalidMode,
    InvalidSize,
}

impl From<io::Error> for FileError {
    fn from(error: io::Error) -> Self {
        Self::System(error.kind())
    }
}

impl fmt::Display for FileError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::System(kind) => kind.fmt(out),
            Self::InvalidUtf8 => out.write_str("file contents are not UTF-8"),
            Self::InvalidMode => out.write_str("invalid file open mode"),
            Self::InvalidSize => out.write_str("invalid file read size"),
        }
    }
}

pub fn read_text(path: impl AsRef<Path>) -> Result<String, FileError> {
    String::from_utf8(fs::read(path)?).map_err(|_| FileError::InvalidUtf8)
}

pub fn write_text(path: impl AsRef<Path>, text: &str) -> Result<(), FileError> {
    fs::write(path, text).map_err(Into::into)
}

pub fn read_bytes(path: impl AsRef<Path>) -> Result<Vec<u8>, FileError> {
    fs::read(path).map_err(Into::into)
}

pub fn write_bytes(path: impl AsRef<Path>, bytes: &[u8]) -> Result<(), FileError> {
    fs::write(path, bytes).map_err(Into::into)
}

pub fn exists(path: impl AsRef<Path>) -> Result<bool, FileError> {
    path.as_ref().try_exists().map_err(Into::into)
}

pub fn open(path: impl AsRef<Path>, mode: &str) -> Result<File, FileError> {
    let mut options = OpenOptions::new();
    match mode {
        "r" => options.read(true),
        "w" => options.write(true).truncate(true).create(true),
        "a" => options.append(true).create(true),
        "r+" => options.read(true).write(true),
        _ => return Err(FileError::InvalidMode),
    };
    options.open(path).map_err(Into::into)
}

pub fn read(file: &mut File, limit: i64) -> Result<Vec<u8>, FileError> {
    let limit = u64::try_from(limit).map_err(|_| FileError::InvalidSize)?;
    let mut bytes = Vec::new();
    file.take(limit).read_to_end(&mut bytes)?;
    Ok(bytes)
}

pub fn write(file: &mut File, bytes: &[u8]) -> Result<i64, FileError> {
    file.write_all(bytes)?;
    Ok(bytes.len() as i64)
}
