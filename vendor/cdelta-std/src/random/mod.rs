use std::{cell::RefCell, fmt, io::Read};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RandomError {
    InvalidRange,
    Entropy,
}

impl fmt::Display for RandomError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(match self {
            Self::InvalidRange => "random range is non-finite or out of bounds",
            Self::Entropy => "cannot initialize random generator",
        })
    }
}

#[derive(Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn seeded(seed: u64) -> Self {
        Self(seed)
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut value = self.0;
        value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
        value ^ (value >> 31)
    }

    fn sample(&mut self, a: i128, b: i128, step: i128) -> i128 {
        let (low, high) = (a.min(b), a.max(b));
        let count = ((high - low) / step + 1) as u128;
        if count == 1 {
            return low;
        }
        let limit = (1_u128 << 64) / count * count;
        loop {
            let draw = u128::from(self.next());
            if draw < limit {
                return low + (draw % count) as i128 * step;
            }
        }
    }

    pub fn integer(&mut self, a: i64, b: i64, step: i64) -> Result<i64, RandomError> {
        Ok(self.sample(i128::from(a), i128::from(b), i128::from(step).abs().max(1)) as i64)
    }

    pub fn float(&mut self, a: f64, b: f64, step: f64) -> Result<f64, RandomError> {
        let (a, b, step) = (decimal_units(a)?, decimal_units(b)?, decimal_units(step)?);
        Ok(self.sample(a, b, step.abs().max(1)) as f64 / 10_000.0)
    }
}

fn decimal_units(value: f64) -> Result<i128, RandomError> {
    const LIMIT: f64 = (1_u64 << 39) as f64;
    if !value.is_finite() || value.abs() > LIMIT {
        return Err(RandomError::InvalidRange);
    }
    let decimal = value.abs().to_string();
    let (whole, fraction) = decimal.split_once('.').unwrap_or((&decimal, ""));
    let whole = whole
        .parse::<i128>()
        .map_err(|_| RandomError::InvalidRange)?;
    let mut digits = fraction.bytes().chain(std::iter::repeat(b'0'));
    let units = (0..4).fold(whole, |units, _| {
        units * 10 + i128::from(digits.next().unwrap() - b'0')
    });
    let rounded = units + i128::from(digits.next().unwrap() >= b'5');
    if rounded >= (1_i128 << 39) * 10_000 {
        return Err(RandomError::InvalidRange);
    }
    Ok(if value.is_sign_negative() {
        -rounded
    } else {
        rounded
    })
}

fn with_rng<T>(sample: impl FnOnce(&mut Rng) -> Result<T, RandomError>) -> Result<T, RandomError> {
    thread_local! { static STATE: RefCell<Option<Rng>> = const { RefCell::new(None) }; }
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        if state.is_none() {
            let mut buffer = [0; 8];
            std::fs::File::open("/dev/urandom")
                .and_then(|mut source| source.read_exact(&mut buffer))
                .map_err(|_| RandomError::Entropy)?;
            *state = Some(Rng::seeded(u64::from_ne_bytes(buffer)));
        }
        sample(state.as_mut().unwrap())
    })
}

pub fn integer(a: i64, b: i64, step: i64) -> Result<i64, RandomError> {
    with_rng(|rng| rng.integer(a, b, step))
}

pub fn float(a: f64, b: f64, step: f64) -> Result<f64, RandomError> {
    with_rng(|rng| rng.float(a, b, step))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeded_draws_replay_and_cover_full_integer_width() {
        let mut a = Rng::seeded(42);
        let mut b = Rng::seeded(42);
        for _ in 0..96 {
            assert_eq!(
                a.integer(i64::MAX, i64::MIN, 1),
                b.integer(i64::MIN, i64::MAX, 1)
            );
            let value = a.integer(15, 1, -3).unwrap();
            assert!([1, 4, 7, 10, 13].contains(&value));
            b.integer(1, 15, 3).unwrap();
        }
    }

    #[test]
    fn decimal_grid_uses_decimal_ties_and_rejects_nonfinite_inputs() {
        assert_eq!(decimal_units(1.00005), Ok(10_001));
        assert_eq!(decimal_units(-1.00005), Ok(-10_001));
        assert_eq!(decimal_units(1e-310), Ok(0));
        assert_eq!(decimal_units(f64::NAN), Err(RandomError::InvalidRange));
        let mut rng = Rng::seeded(2);
        for _ in 0..50 {
            assert!([1.0, 4.0, 7.0, 10.0, 13.0].contains(&rng.float(1.0, 15.0, 3.0).unwrap()));
        }
    }
}
