mod civil;
mod zone;

use super::ScheduleError;
use civil::{DAY, END, FIRST};
use zone::Zone;

pub fn database_version() -> &'static str {
    zone::version()
}

pub fn timestamp(text: &str) -> Result<i64, ScheduleError> {
    let bad = ScheduleError::new("expected a UTC timestamp in YYYY-MM-DDTHH:MM:SSZ form");
    let (date, time) = text
        .strip_suffix('Z')
        .and_then(|text| text.split_once('T'))
        .ok_or(bad)?;
    if date.len() != 10 || time.len() != 8 {
        return Err(bad);
    }
    let timestamp = civil::date(date).ok_or(bad)? * DAY + civil::clock(time).ok_or(bad)?;
    if !(FIRST..END).contains(&timestamp) {
        return Err(ScheduleError::new("UTC timestamp is outside 1970–2100"));
    }
    Ok(timestamp)
}

pub(super) struct Cron {
    minute: Field,
    hour: Field,
    day: Field,
    month: Field,
    weekday: Field,
    zone: Zone,
}

struct Field {
    bits: u64,
    wildcard: bool,
}

impl Field {
    fn parse(text: &str, low: u32, high: u32) -> Result<Self, ScheduleError> {
        let invalid = ScheduleError::new("invalid cron field: check its numbers, ranges and steps");
        let number = |value: &str| {
            value
                .parse::<u32>()
                .ok()
                .filter(|n| (low..=high).contains(n))
                .ok_or(invalid)
        };
        let mut bits = 0;
        for token in text.split(',') {
            let (values, step) = match token.split_once('/') {
                Some((values, step)) => (
                    values,
                    step.parse::<usize>()
                        .ok()
                        .filter(|n| *n > 0)
                        .ok_or(invalid)?,
                ),
                None => (token, 1),
            };
            let (first, last) = if values == "*" {
                (low, high)
            } else if let Some((first, last)) = values.split_once('-') {
                (number(first)?, number(last)?)
            } else {
                let single = number(values)?;
                (single, if token.contains('/') { high } else { single })
            };
            if first > last {
                return Err(invalid);
            }
            for value in (first..=last).step_by(step) {
                bits |= 1 << value;
            }
        }
        Ok(Self {
            bits,
            wildcard: text.starts_with('*'),
        })
    }

    fn includes(&self, n: u32) -> bool {
        self.bits & (1 << n) != 0
    }

    fn from(&self, n: u32) -> Option<i64> {
        let bits = self.bits & (u64::MAX << n);
        (bits != 0).then(|| i64::from(bits.trailing_zeros()))
    }
}

impl Cron {
    pub fn parse(rule: &str, zone: &str) -> Result<Self, ScheduleError> {
        let fields: Vec<_> = rule.split_whitespace().collect();
        let [minute, hour, day, month, weekday] = fields.as_slice() else {
            return Err(ScheduleError::new(
                "cron requires minute, hour, day of month, month, and day of week",
            ));
        };
        let mut weekday = Field::parse(weekday, 0, 7)?;
        if weekday.includes(7) {
            weekday.bits |= 1;
        }
        Ok(Self {
            minute: Field::parse(minute, 0, 59)?,
            hour: Field::parse(hour, 0, 23)?,
            day: Field::parse(day, 1, 31)?,
            month: Field::parse(month, 1, 12)?,
            weekday,
            zone: Zone::parse(zone)?,
        })
    }

    pub fn next_after(&self, cursor: i64) -> Option<i64> {
        let mut start = cursor.saturating_add(1).max(FIRST);
        while start < END {
            let segment = self.zone.segment(start);
            let first = start.max(segment.skip_until);
            let local = first + segment.offset;
            let limit = segment.end + segment.offset;
            if first < segment.end
                && let Some(candidate) = self.next_local(local, limit)
            {
                return Some(candidate - segment.offset);
            }
            start = segment.end;
        }
        None
    }

    fn next_local(&self, start: i64, end: i64) -> Option<i64> {
        let start = (start + 59).div_euclid(60) * 60;
        for day in start.div_euclid(DAY)..=(end - 1).div_euclid(DAY) {
            let (_, month, monthday) = civil::from_days(day);
            let day_of_week = self.weekday.includes((day + 4).rem_euclid(7) as u32);
            let day_of_month = self.day.includes(monthday);
            let matches_days = if self.day.wildcard || self.weekday.wildcard {
                day_of_month && day_of_week
            } else {
                day_of_month || day_of_week
            };
            if !self.month.includes(month) || !matches_days {
                continue;
            }
            let day_start = day * DAY;
            let from = (start - day_start).max(0);
            let mut first_hour = (from / 3600) as u32;
            while let Some(hour) = self.hour.from(first_hour) {
                let hour_start = hour * 3600;
                let minimum = (from - hour_start).max(0) / 60;
                if let Some(minute) = self.minute.from(minimum as u32) {
                    let candidate = day_start + hour_start + minute * 60;
                    return (candidate < end).then_some(candidate);
                }
                first_hour = hour as u32 + 1;
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_cron_fields_and_combines_day_restrictions() {
        let cron = Cron::parse("5,15-25/5 8-10/2 13 * 1", "UTC").unwrap();
        assert_eq!(
            cron.next_after(timestamp("2027-01-03T00:00:00Z").unwrap()),
            Some(timestamp("2027-01-04T08:05:00Z").unwrap())
        );
        assert_eq!(
            cron.next_after(timestamp("2027-01-12T00:00:00Z").unwrap()),
            Some(timestamp("2027-01-13T08:05:00Z").unwrap())
        );
        for invalid in [
            "*",
            "0 25 * * *",
            "1-0 * * * *",
            "*/0 * * * *",
            "0 0 * */2 8",
        ] {
            assert!(Cron::parse(invalid, "UTC").is_err());
        }
        assert!(timestamp("2027-02-29T00:00:00Z").is_err());
    }

    #[test]
    fn eastern_alias_uses_new_york_offsets_in_winter_and_summer() {
        for zone in ["America/New_York", "US/Eastern"] {
            let cron = Cron::parse("0 9 * * *", zone).unwrap();
            for (start, next) in [
                ("2027-01-03T00:00:00Z", "2027-01-03T14:00:00Z"),
                ("2027-07-03T00:00:00Z", "2027-07-03T13:00:00Z"),
            ] {
                assert_eq!(
                    cron.next_after(timestamp(start).unwrap()),
                    Some(timestamp(next).unwrap()),
                    "{zone} from {start}"
                );
            }
        }
    }

    #[test]
    fn skips_spring_gap_and_fires_once_during_the_fall_fold() {
        let cron = Cron::parse("30 2 * * *", "Europe/Madrid").unwrap();
        for (start, next) in [
            ("2027-03-27T23:00:00Z", "2027-03-29T00:30:00Z"),
            ("2027-10-30T23:00:00Z", "2027-10-31T00:30:00Z"),
            ("2027-10-31T00:30:00Z", "2027-11-01T01:30:00Z"),
        ] {
            assert_eq!(
                cron.next_after(timestamp(start).unwrap()),
                Some(timestamp(next).unwrap())
            );
        }
        assert!(Cron::parse("* * * * *", "../etc/passwd").is_err());
    }
}
