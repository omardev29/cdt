#![forbid(unsafe_code)]

//! Rust services shared by C∆ backends.

#[cfg(feature = "collections")]
pub mod collections;
#[cfg(feature = "console")]
pub mod console;
#[cfg(feature = "files")]
pub mod files;
#[cfg(feature = "math")]
pub mod math;
#[cfg(feature = "random")]
pub mod random;
#[cfg(feature = "range")]
pub mod range;
#[cfg(feature = "text")]
pub mod text;
#[cfg(feature = "time")]
pub mod time;

#[cfg(any(feature = "console", feature = "text"))]
fn parse_finite_float(text: &str) -> Option<f64> {
    let value: f64 = text.trim().parse().ok()?;
    value.is_finite().then_some(value)
}

#[cfg(feature = "cli")]
pub mod cli;
#[cfg(feature = "schedule")]
pub mod schedule;
#[cfg(feature = "watchsys")]
pub mod watchsys;

#[cfg(feature = "task")]
pub mod task;
#[cfg(feature = "thread")]
pub mod thread;
