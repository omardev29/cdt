//! Exercise the exact vendored standard library used in the generated project.
use std::convert::TryFrom;
#[allow(dead_code)]
#[path = "../vendor/cdelta-std/src/math/mod.rs"]
mod math;

#[kani::proof]
fn checked_i8_matches_wide_integers() {
    let a: i8 = kani::any();
    let b: i8 = kani::any();
    let (x, y) = (i16::from(a), i16::from(b));
    let narrow = |z: i16| i8::try_from(z).map_err(|_| math::MathError::Overflow);
    assert_eq!(math::checked_add(a, b), narrow(x + y));
    assert_eq!(math::checked_mul(a, b), narrow(x * y));
    let div = if y == 0 {
        Err(math::MathError::ZeroDivisor)
    } else {
        narrow(x / y)
    };
    assert_eq!(math::checked_div(a, b), div);
}

#[kani::proof]
fn checked_int_add_matches_wide_integers() {
    let a: i64 = kani::any();
    let b: i64 = kani::any();
    let exact = i128::from(a) + i128::from(b);
    assert_eq!(
        math::checked_add(a, b),
        i64::try_from(exact).map_err(|_| math::MathError::Overflow)
    );
}
