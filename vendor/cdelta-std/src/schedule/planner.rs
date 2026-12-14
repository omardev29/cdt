use std::{
    cmp::Reverse,
    collections::{BTreeMap, BinaryHeap},
    path::Path,
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use super::{ScheduleError, calendar::Cron, state::State};

pub struct Planner {
    state: State,
    jobs: BTreeMap<String, Job>,
    queue: BinaryHeap<Reverse<(i64, String)>>,
}

struct Job {
    key: String,
    rule: Rule,
}

enum Rule {
    Interval(i64),
    Once(i64),
    Cron(Cron),
}

impl Rule {
    fn next_after(&self, clock: i64) -> Option<i64> {
        match self {
            Self::Interval(seconds) => clock.checked_add(*seconds),
            Self::Once(at) => (*at > clock).then_some(*at),
            Self::Cron(rule) => rule.next_after(clock),
        }
    }
}

fn now() -> Result<i64, ScheduleError> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|time| i64::try_from(time.as_secs()).ok())
        .ok_or_else(|| {
            ScheduleError::new("system clock is outside the scheduler's supported range")
        })
}

impl Planner {
    pub fn new(state: Option<&str>) -> Result<Self, ScheduleError> {
        Ok(Self {
            state: State::open(state.map(Path::new))?,
            jobs: BTreeMap::new(),
            queue: BinaryHeap::new(),
        })
    }

    pub fn add_interval(&mut self, id: &str, seconds: i64) -> Result<(), ScheduleError> {
        if seconds <= 0 {
            return Err(ScheduleError::new(
                "an interval job needs a positive number of seconds",
            ));
        }
        self.add(
            id,
            format!("interval:{seconds}"),
            Rule::Interval(seconds),
            now()?,
        )
    }

    pub fn add_once(&mut self, id: &str, at: i64) -> Result<(), ScheduleError> {
        if at < 0 {
            return Err(ScheduleError::new(
                "a one-shot job needs non-negative Unix seconds",
            ));
        }
        self.add(id, format!("once:{at}"), Rule::Once(at), now()?)
    }

    pub fn add_cron(&mut self, id: &str, fields: &str, zone: &str) -> Result<(), ScheduleError> {
        let rule = Cron::parse(fields, zone)?;
        let clock = now()?;
        if rule.next_after(clock.saturating_sub(1)).is_none() {
            return Err(ScheduleError::new(
                "cron rule has no remaining occurrence in the calendar range",
            ));
        }
        let fields = fields.split_whitespace().collect::<Vec<_>>().join(" ");
        self.add(id, format!("cron:{zone}:{fields}"), Rule::Cron(rule), clock)
    }

    fn add(&mut self, id: &str, key: String, rule: Rule, clock: i64) -> Result<(), ScheduleError> {
        if id.is_empty() || id.contains(char::is_control) || self.jobs.contains_key(id) {
            return Err(ScheduleError::new(
                "job IDs must be unique, nonempty, and free of control characters",
            ));
        }
        let fresh = if matches!(rule, Rule::Interval(_)) {
            clock
        } else {
            clock.saturating_sub(1)
        };
        let saved = self.state.cursor(id, &key);
        let cursor = saved.unwrap_or(fresh);
        let next = rule.next_after(cursor);
        if matches!(rule, Rule::Interval(_)) && next.is_none() {
            return Err(ScheduleError::new(
                "the next interval occurrence exceeds the scheduler's range",
            ));
        }
        if saved.is_none() {
            self.state.save(id, &key, cursor)?;
        }
        self.jobs.insert(id.into(), Job { key, rule });
        if let Some(at) = next {
            self.queue.push(Reverse((at, id.into())));
        }
        Ok(())
    }

    pub fn take(&mut self) -> Result<Option<String>, ScheduleError> {
        self.take_at(now()?)
    }

    fn take_at(&mut self, clock: i64) -> Result<Option<String>, ScheduleError> {
        let Some(Reverse((at, id))) = self.queue.peek() else {
            return Ok(None);
        };
        if *at > clock {
            return Ok(None);
        }
        let job = &self.jobs[id];
        self.state.save(id, &job.key, clock)?;
        let Reverse((_, id)) = self.queue.pop().unwrap();
        if let Some(next) = job.rule.next_after(clock) {
            self.queue.push(Reverse((next, id.clone())));
        }
        Ok(Some(id))
    }

    pub fn wait_next(&mut self) -> Result<Option<String>, ScheduleError> {
        while let Some(Reverse((at, _))) = self.queue.peek() {
            let clock = now()?;
            if *at <= clock {
                return self.take_at(clock);
            }
            // Re-read the wall clock periodically to account for clock adjustments.
            thread::sleep(Duration::from_secs((*at - clock).min(30) as u64));
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, process};

    #[test]
    fn returns_due_jobs_in_order_and_coalesces_late_ticks() {
        let mut planner = Planner::new(None).unwrap();
        planner
            .add("interval", "i".into(), Rule::Interval(10), 100)
            .unwrap();
        planner
            .add("once", "o".into(), Rule::Once(105), 100)
            .unwrap();
        assert_eq!(planner.take_at(104).unwrap(), None);
        assert_eq!(planner.take_at(150).unwrap().as_deref(), Some("once"));
        assert_eq!(planner.take_at(150).unwrap().as_deref(), Some("interval"));
        assert_eq!(planner.take_at(150).unwrap(), None);
        assert_eq!(planner.take_at(160).unwrap().as_deref(), Some("interval"));
    }

    #[test]
    fn resumes_each_job_once_and_remembers_completed_one_shots() {
        let path = std::env::temp_dir().join(format!(
            "schedule-state-{}-{}",
            process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let state = Some(path.to_str().unwrap());
        for (time, once) in [(100, Some("once")), (200, None)] {
            let mut planner = Planner::new(state).unwrap();
            assert!(Planner::new(state).is_err());
            planner
                .add("once", "o".into(), Rule::Once(105), time)
                .unwrap();
            planner
                .add("ticks", "i".into(), Rule::Interval(3), time)
                .unwrap();
            assert_eq!(planner.take_at(time + 5).unwrap().as_deref(), Some("ticks"));
            assert_eq!(planner.take_at(time + 5).unwrap().as_deref(), once);
            assert_eq!(planner.take_at(time + 5).unwrap(), None);
        }
        let mut lock = path.as_os_str().to_os_string();
        lock.push(".lock");
        fs::remove_file(path).unwrap();
        fs::remove_file(lock).unwrap();
    }
}
