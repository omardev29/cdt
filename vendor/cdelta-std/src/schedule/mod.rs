//! Cooperative interval scheduling on a monotonic clock.

mod calendar;
mod planner;
mod state;

pub use calendar::{database_version, timestamp};
pub use planner::Planner;

use std::{
    fmt, io, thread,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScheduleError {
    Invalid(&'static str),
    Io(io::ErrorKind),
}

impl ScheduleError {
    pub(super) const fn new(message: &'static str) -> Self {
        Self::Invalid(message)
    }
}

impl From<io::Error> for ScheduleError {
    fn from(error: io::Error) -> Self {
        Self::Io(error.kind())
    }
}

const INVALID_INTERVAL: ScheduleError = ScheduleError::new(
    "the schedule interval must be positive, finite, and fit in signed nanoseconds",
);

impl fmt::Display for ScheduleError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(message) => out.write_str(message),
            Self::Io(kind) => kind.fmt(out),
        }
    }
}

pub struct Schedule {
    interval: Duration,
    last: Instant,
}

impl Schedule {
    fn new(interval: Duration) -> Result<Self, ScheduleError> {
        if interval.is_zero() || interval > Duration::from_nanos(i64::MAX as u64) {
            return Err(INVALID_INTERVAL);
        }
        Ok(Self {
            interval,
            last: Instant::now(),
        })
    }

    /// Claims one pending tick. Overdue ticks are coalesced.
    pub fn pending(&mut self) -> bool {
        self.pending_at(Instant::now())
    }

    fn pending_at(&mut self, now: Instant) -> bool {
        if now.duration_since(self.last) < self.interval {
            return false;
        }
        self.last = now;
        true
    }

    /// Blocks the caller until it claims the next tick.
    pub fn wait(&mut self) {
        while !self.pending() {
            thread::sleep(self.interval.saturating_sub(self.last.elapsed()));
        }
    }
}

pub fn every(seconds: f64) -> Result<Schedule, ScheduleError> {
    Schedule::new(Duration::try_from_secs_f64(seconds).map_err(|_| INVALID_INTERVAL)?)
}

pub fn every_int(seconds: i64) -> Result<Schedule, ScheduleError> {
    Schedule::new(Duration::from_secs(
        u64::try_from(seconds).map_err(|_| INVALID_INTERVAL)?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coalesces_overdue_ticks() {
        let mut job = every_int(2).unwrap();
        let start = job.last;
        assert!(!job.pending_at(start + Duration::from_secs(1)));
        assert!(job.pending_at(start + Duration::from_secs(20)));
        assert!(!job.pending_at(start + Duration::from_secs(21)));
        assert!(job.pending_at(start + Duration::from_secs(22)));
    }

    #[test]
    fn checks_intervals() {
        for seconds in [0.0, -1.0, f64::NAN, f64::INFINITY, 1e10] {
            assert!(every(seconds).is_err());
        }
        assert!(every_int(i64::MAX).is_err());
    }
}
