pub const DAY: i64 = 86_400;
pub const FIRST: i64 = 0;
pub const END: i64 = 4_133_980_800; // 2101-01-01T00:00:00Z

// Gregorian calendar arithmetic, using 400-year cycles.
pub fn from_days(days: i64) -> (i64, u32, u32) {
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let day = days.rem_euclid(146_097);
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let march_day = day - (365 * year + year / 4 - year / 100);
    let march_month = (5 * march_day + 2) / 153;
    let month = (march_month + 2) % 12 + 1;
    let month_day = march_day - (153 * march_month + 2) / 5 + 1;
    (
        year + era * 400 + i64::from(month <= 2),
        month as u32,
        month_day as u32,
    )
}

pub fn days_from(year: i64, month: u32, day: u32) -> Option<i64> {
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let march_year = year - i64::from(month <= 2);
    let era = march_year.div_euclid(400);
    let y = march_year.rem_euclid(400);
    let m = i64::from((month + 9) % 12);
    let days = era * 146_097 + 365 * y + y / 4 - y / 100 + (153 * m + 2) / 5 + i64::from(day)
        - 1
        - 719_468;
    (from_days(days) == (year, month, day)).then_some(days)
}

pub fn date(text: &str) -> Option<i64> {
    let mut parts = text.split('-');
    let year: i64 = parts.next()?.parse().ok()?;
    let month = parts.next()?.parse().ok()?;
    let day = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1969..=2101).contains(&year) {
        return None;
    }
    days_from(year, month, day)
}

pub fn clock(text: &str) -> Option<i64> {
    let mut parts = text.split(':');
    let hour: i64 = parts.next()?.parse().ok()?;
    let minute: i64 = parts.next().unwrap_or("0").parse().ok()?;
    let second: i64 = parts.next().unwrap_or("0").parse().ok()?;
    if parts.next().is_some()
        || !(0..24).contains(&hour)
        || !(0..60).contains(&minute)
        || !(0..60).contains(&second)
    {
        return None;
    }
    Some(hour * 3600 + minute * 60 + second)
}
