use std::{
    fmt,
    sync::OnceLock,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// Nanoseconds on a process-local monotonic clock.
pub fn monotonic_now() -> i64 {
    static START: OnceLock<Instant> = OnceLock::new();
    let nanos = START.get_or_init(Instant::now).elapsed().as_nanos();
    i64::try_from(nanos).unwrap_or(i64::MAX)
}

/// Signed Unix nanoseconds. Saturates outside the integer's representable interval.
pub fn wall_now() -> i64 {
    let nanos = match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(duration) => duration.as_nanos() as i128,
        Err(error) => -(error.duration().as_nanos() as i128),
    };
    nanos.clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64
}

const MAX_SLEEP: Duration = Duration::from_nanos(i64::MAX as u64);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TimeError;

impl fmt::Display for TimeError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("sleep duration must be finite, non-negative and fit in signed nanoseconds")
    }
}

/// Suspends the calling thread for a whole number of seconds.
pub fn sleep_int(seconds: i64) -> Result<(), TimeError> {
    let seconds = u64::try_from(seconds).map_err(|_| TimeError)?;
    sleep_duration(Duration::from_secs(seconds))
}

/// Suspends the calling thread for seconds, allowing fractional seconds.
pub fn sleep(seconds: f64) -> Result<(), TimeError> {
    let duration = Duration::try_from_secs_f64(seconds).map_err(|_| TimeError)?;
    sleep_duration(duration)
}

fn sleep_duration(duration: Duration) -> Result<(), TimeError> {
    if duration > MAX_SLEEP {
        return Err(TimeError);
    }
    if duration.is_zero() {
        thread::yield_now();
    } else {
        thread::sleep(duration);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_succeeds_and_fractional_sleep_uses_seconds() {
        assert_eq!(sleep_int(0), Ok(()));
        assert_eq!(sleep(0.0), Ok(()));
        let start = Instant::now();
        assert_eq!(sleep(0.002), Ok(()));
        assert!(start.elapsed() >= Duration::from_millis(2));
    }

    #[test]
    fn rejects_invalid_and_out_of_range_durations() {
        for seconds in [-1.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 1e10] {
            assert_eq!(sleep(seconds), Err(TimeError));
        }
        assert_eq!(sleep_int(-1), Err(TimeError));
        assert_eq!(sleep_int(i64::MAX), Err(TimeError));
    }
}
