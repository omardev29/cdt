//! Compact, exclusive integer ranges shared by C∆ backends.

use core::fmt;

mod slice;
pub use slice::SliceError;

/// A reusable, allocation-free arithmetic progression.
#[derive(Clone, Copy, Debug)]
pub struct Range {
    start: i64,
    stop: i64,
    step: i64,
}

impl Range {
    #[inline]
    pub fn new(start: i64, stop: i64, step: i64) -> Option<Self> {
        (step != 0).then_some(Self { start, stop, step })
    }

    pub const fn start(self) -> i64 {
        self.start
    }

    pub const fn stop(self) -> i64 {
        self.stop
    }

    pub const fn step(self) -> i64 {
        self.step
    }

    pub fn len(self) -> u64 {
        let start = i128::from(self.start);
        let stop = i128::from(self.stop);
        let step = i128::from(self.step);
        let (distance, stride) = if step > 0 {
            (stop - start, step)
        } else {
            (start - stop, -step)
        };
        if distance <= 0 {
            0
        } else {
            ((distance - 1) / stride + 1) as u64
        }
    }

    pub fn is_empty(self) -> bool {
        !self.before_stop(self.start)
    }

    pub fn get(self, index: i64) -> Option<i64> {
        let length = i128::from(self.len());
        let index = i128::from(index);
        let offset = if index < 0 { length + index } else { index };
        if offset < 0 || offset >= length {
            return None;
        }
        let value = i128::from(self.start) + offset * i128::from(self.step);
        i64::try_from(value).ok()
    }

    pub fn index(self, value: i64) -> Option<u64> {
        let delta = i128::from(value) - i128::from(self.start);
        let step = i128::from(self.step);
        if delta % step != 0 || !self.before_stop(value) {
            return None;
        }
        u64::try_from(delta / step).ok()
    }

    pub fn contains(self, value: i64) -> bool {
        self.index(value).is_some()
    }

    fn before_stop(self, value: i64) -> bool {
        if self.step > 0 {
            value < self.stop
        } else {
            value > self.stop
        }
    }
}

impl PartialEq for Range {
    fn eq(&self, other: &Self) -> bool {
        let length = self.len();
        length == other.len()
            && (length == 0 || self.start == other.start)
            && (length <= 1 || self.step == other.step)
    }
}

impl Eq for Range {}

impl fmt::Display for Range {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.step == 1 {
            write!(out, "range({}, {})", self.start, self.stop)
        } else {
            write!(out, "range({}, {}, {})", self.start, self.stop, self.step)
        }
    }
}

pub struct Iter {
    range: Range,
    next: Option<i64>,
}

impl Iterator for Iter {
    type Item = i64;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        let value = self.next?;
        if !self.range.before_stop(value) {
            self.next = None;
            return None;
        }
        self.next = value.checked_add(self.range.step);
        Some(value)
    }
}

impl IntoIterator for Range {
    type Item = i64;
    type IntoIter = Iter;

    #[inline]
    fn into_iter(self) -> Self::IntoIter {
        Iter {
            range: self,
            next: Some(self.start),
        }
    }
}

#[cfg(test)]
mod tests;
