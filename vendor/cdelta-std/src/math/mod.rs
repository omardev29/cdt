use std::fmt;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MathError {
    Overflow,
    ZeroDivisor,
}

impl fmt::Display for MathError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(match self {
            Self::Overflow => "integer overflow",
            Self::ZeroDivisor => "integer divisor is zero",
        })
    }
}

pub trait Checked: Sized + Copy {
    fn add(self, right: Self) -> Result<Self, MathError>;
    fn mul(self, right: Self) -> Result<Self, MathError>;
    fn div(self, right: Self) -> Result<Self, MathError>;
}
macro_rules! checked {
    ($($kind:ty),*) => {$(
        impl Checked for $kind {
            fn add(self, right: Self) -> Result<Self, MathError> {
                self.checked_add(right).ok_or(MathError::Overflow)
            }
            fn mul(self, right: Self) -> Result<Self, MathError> {
                self.checked_mul(right).ok_or(MathError::Overflow)
            }
            fn div(self, right: Self) -> Result<Self, MathError> {
                if right == 0 { Err(MathError::ZeroDivisor) } else {
                    self.checked_div(right).ok_or(MathError::Overflow)
                }
            }
        }
    )*};
}
checked!(i8, i16, i32, i64, u8, u16, u32, u64, usize);

pub fn checked_add<T: Checked>(left: T, right: T) -> Result<T, MathError> {
    left.add(right)
}
pub fn checked_mul<T: Checked>(left: T, right: T) -> Result<T, MathError> {
    left.mul(right)
}
pub fn checked_div<T: Checked>(left: T, right: T) -> Result<T, MathError> {
    left.div(right)
}
