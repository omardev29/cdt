//! Polling snapshots for file and directory watches.

use std::{
    collections::BTreeMap,
    fmt, fs, io,
    path::{Path, PathBuf},
    time::SystemTime,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WatchError {
    Io(io::ErrorKind),
    NonUtf8Path,
}

impl fmt::Display for WatchError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(kind) => kind.fmt(out),
            Self::NonUtf8Path => out.write_str("a watched path cannot be represented as UTF-8"),
        }
    }
}

impl From<io::Error> for WatchError {
    fn from(error: io::Error) -> Self {
        Self::Io(error.kind())
    }
}

#[derive(Eq, PartialEq)]
struct Stamp {
    kind: fs::FileType,
    len: u64,
    modified: Option<SystemTime>,
}

#[derive(Clone)]
pub struct WatchEvent {
    path: String,
    kind: &'static str,
}

impl WatchEvent {
    pub fn path(&self) -> String {
        self.path.clone()
    }

    pub fn kind(&self) -> &'static str {
        self.kind
    }
}

pub struct Watcher {
    root: PathBuf,
    recursive: bool,
    previous: BTreeMap<PathBuf, Stamp>,
}

pub fn watch(path: impl AsRef<Path>, recursive: bool) -> Result<Watcher, WatchError> {
    let root = std::path::absolute(path)?;
    let previous = snapshot(&root, recursive)?;
    Ok(Watcher {
        root,
        recursive,
        previous,
    })
}

impl Watcher {
    /// Returns changes in path order and advances the snapshot on success.
    pub fn poll(&mut self) -> Result<Vec<WatchEvent>, WatchError> {
        let current = snapshot(&self.root, self.recursive)?;
        let mut events = Vec::new();
        for (path, stamp) in &current {
            match self.previous.get(path) {
                None => events.push(event(path, "created")?),
                Some(previous) if previous != stamp => events.push(event(path, "modified")?),
                _ => {}
            }
        }
        for path in self.previous.keys() {
            if !current.contains_key(path) {
                events.push(event(path, "deleted")?);
            }
        }
        events.sort_unstable_by(|a, b| a.path.cmp(&b.path));
        self.previous = current;
        Ok(events)
    }
}

fn event(path: &Path, kind: &'static str) -> Result<WatchEvent, WatchError> {
    let path = path.to_str().ok_or(WatchError::NonUtf8Path)?.to_owned();
    Ok(WatchEvent { path, kind })
}

fn snapshot(root: &Path, recursive: bool) -> Result<BTreeMap<PathBuf, Stamp>, WatchError> {
    let mut snapshot = BTreeMap::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(path) = pending.pop() {
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error.into()),
        };
        let kind = metadata.file_type();
        let directory = kind.is_dir();
        if directory && (recursive || path == root) {
            match fs::read_dir(&path) {
                Ok(children) => {
                    for child in children {
                        pending.push(child?.path());
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error.into()),
            }
        }
        let stamp = if directory {
            Stamp {
                kind,
                len: 0,
                modified: None,
            }
        } else {
            Stamp {
                kind,
                len: metadata.len(),
                modified: metadata.modified().ok(),
            }
        };
        snapshot.insert(path, stamp);
    }
    Ok(snapshot)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{process, time::UNIX_EPOCH};

    struct Directory(PathBuf);

    impl Drop for Directory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn watches_nested_creations_and_deletions_only_when_recursive() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = Directory(
            std::env::temp_dir().join(format!("cdelta-std-watch-{}-{nonce}", process::id())),
        );
        let sub = directory.0.join("sub");
        fs::create_dir_all(&sub).unwrap();
        let mut shallow = watch(&directory.0, false).unwrap();
        let mut recursive = watch(&directory.0, true).unwrap();
        let file = sub.join("file");
        fs::write(&file, "first").unwrap();
        assert!(shallow.poll().unwrap().is_empty());
        let created = recursive.poll().unwrap();
        assert_eq!(created.len(), 1);
        assert!(created[0].path().ends_with("file"));
        assert_eq!(created[0].kind(), "created");
        fs::remove_file(file).unwrap();
        let deleted = recursive.poll().unwrap();
        assert_eq!(deleted.len(), 1);
        assert_eq!(deleted[0].kind(), "deleted");
        assert!(recursive.poll().unwrap().is_empty());
    }
}
