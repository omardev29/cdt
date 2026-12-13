use std::fmt;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ParseError;

impl fmt::Display for ParseError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("invalid or out-of-range number")
    }
}

pub fn parse_int(text: &str) -> Result<i64, ParseError> {
    text.trim().parse().map_err(|_| ParseError)
}

pub fn parse_float(text: &str) -> Result<f64, ParseError> {
    let value: f64 = text.trim().parse().map_err(|_| ParseError)?;
    if value.is_finite() {
        Ok(value)
    } else {
        Err(ParseError)
    }
}

pub fn trim(text: &str) -> &str {
    text.trim()
}

pub fn split<'a, 'b>(text: &'a str, separator: &'b str) -> std::str::Split<'a, &'b str> {
    text.split(separator)
}

pub fn len_bytes(text: &str) -> i64 {
    text.len() as i64
}
pub fn len_chars(text: &str) -> i64 {
    text.chars().count() as i64
}

pub fn starts_with(text: &str, prefix: &str) -> bool {
    text.starts_with(prefix)
}
pub fn ends_with(text: &str, suffix: &str) -> bool {
    text.ends_with(suffix)
}
pub fn find(text: &str, part: &str) -> Option<i64> {
    text.find(part).map(|offset| offset as i64)
}
