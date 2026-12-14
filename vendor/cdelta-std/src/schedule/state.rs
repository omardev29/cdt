use std::{
    collections::BTreeMap,
    ffi::OsString,
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use super::ScheduleError;

static NONCE: AtomicU64 = AtomicU64::new(0);

pub(super) struct State {
    path: Option<PathBuf>,
    _lock: Option<File>,
    entries: BTreeMap<String, (String, i64)>,
}

impl State {
    pub fn open(path: Option<&Path>) -> Result<Self, ScheduleError> {
        let path = path.map(std::path::absolute).transpose()?;
        let mut entries = BTreeMap::new();
        let lock = if let Some(path) = &path {
            let mut lock_path = path.as_os_str().to_os_string();
            lock_path.push(".lock");
            let lock = OpenOptions::new()
                .create(true)
                .truncate(false)
                .write(true)
                .open(lock_path)?;
            lock.try_lock().map_err(io::Error::from)?;
            match fs::read_to_string(path) {
                Ok(content) => {
                    let malformed = ScheduleError::new("invalid scheduler state file");
                    let mut lines = content.lines();
                    if lines.next() != Some("CDELTA-SCHEDULE 1") {
                        return Err(malformed);
                    }
                    for line in lines {
                        let mut parts = line.split('\t');
                        let id = parts.next().ok_or(malformed)?;
                        let rule = parts.next().ok_or(malformed)?;
                        let cursor = parts
                            .next()
                            .and_then(|value| value.parse::<i64>().ok())
                            .ok_or(malformed)?;
                        if parts.next().is_some()
                            || entries.insert(id.into(), (rule.into(), cursor)).is_some()
                        {
                            return Err(malformed);
                        }
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
            Some(lock)
        } else {
            None
        };
        Ok(Self {
            path,
            _lock: lock,
            entries,
        })
    }

    pub fn cursor(&self, id: &str, rule: &str) -> Option<i64> {
        self.entries
            .get(id)
            .filter(|(saved, _)| saved == rule)
            .map(|(_, cursor)| *cursor)
    }

    pub fn save(&mut self, id: &str, rule: &str, cursor: i64) -> Result<(), ScheduleError> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        let old = self.entries.insert(id.into(), (rule.into(), cursor));
        if let Err(error) = write_state(path, &self.entries) {
            if let Some(old) = old {
                self.entries.insert(id.into(), old);
            } else {
                self.entries.remove(id);
            }
            return Err(error.into());
        }
        Ok(())
    }
}

fn write_state(path: &Path, entries: &BTreeMap<String, (String, i64)>) -> io::Result<()> {
    let name = path.file_name().ok_or(io::ErrorKind::InvalidInput)?;
    let (temporary, mut file) = loop {
        let id = NONCE.fetch_add(1, Ordering::Relaxed);
        let mut temporary = OsString::from(".");
        temporary.push(name);
        temporary.push(format!(".{}.{id}.tmp", std::process::id()));
        let temporary = path.with_file_name(temporary);
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
        {
            Ok(file) => break (temporary, file),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    };
    let written = (|| {
        writeln!(file, "CDELTA-SCHEDULE 1")?;
        for (id, (rule, cursor)) in entries {
            writeln!(file, "{id}\t{rule}\t{cursor}")?;
        }
        file.sync_all()
    })();
    drop(file);
    let result = written.and_then(|()| fs::rename(&temporary, path));
    if result.is_err() {
        let _ = fs::remove_file(temporary);
    }
    result
}
