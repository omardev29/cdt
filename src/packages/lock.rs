use std::{
    fs,
    path::{Path, PathBuf},
};

use crate::{cli::Options, driver::scratch::Scratch};

use super::manifest::Manifest;

pub fn validate(
    root: &Path,
    packages: &[Manifest],
    options: &Options,
) -> Result<Option<Update>, String> {
    let path = root.join("cdt.lock");
    let key = resolution_key(packages, options);
    let resolution = graph(packages);
    let existing = match fs::read_to_string(&path) {
        Ok(source) => source
            .parse::<toml::Table>()
            .map_err(|error| format!("{}: {error}", path.display()))?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => toml::Table::new(),
        Err(error) => return Err(format!("{}: {error}", path.display())),
    };
    if existing
        .get("version")
        .is_some_and(|version| version.as_integer() != Some(1))
    {
        return Err("unsupported cdt.lock version".into());
    }
    let previous = existing
        .get("resolutions")
        .and_then(toml::Value::as_table)
        .and_then(|set| set.get(&key));
    if previous == Some(&resolution) {
        return Ok(None);
    }
    if options.locked {
        let target = options
            .target
            .clone()
            .unwrap_or_else(crate::cli::native_linux_target);
        let profile = if options.release { "release" } else { "debug" };
        return Err(format!(
            "{} is missing or stale for {profile} on {target}. Build without --locked to update it.",
            path.display()
        ));
    }
    Ok(Some(Update {
        path,
        key,
        resolution,
        installs: existing.get("installs").cloned(),
        manifest: fs::read(root.join("cdt.toml")).map_err(|error| error.to_string())?,
    }))
}

fn resolution_key(packages: &[Manifest], options: &Options) -> String {
    let target = options
        .target
        .clone()
        .unwrap_or_else(crate::cli::native_linux_target);
    let config = packages[0]
        .flags
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect::<Vec<_>>()
        .join(",");
    let profile = if options.release { "release" } else { "debug" };
    format!("{target}:{profile}:{config}")
}

pub(super) fn record(
    lock: &mut toml::Table,
    packages: &[Manifest],
    options: &Options,
) -> Result<(), String> {
    set(lock, resolution_key(packages, options), graph(packages))
}

fn set(lock: &mut toml::Table, key: String, resolution: toml::Value) -> Result<(), String> {
    if lock
        .get("version")
        .is_some_and(|version| version.as_integer() != Some(1))
    {
        return Err("unsupported cdt.lock version".into());
    }
    lock.insert("version".into(), toml::Value::Integer(1));
    lock.entry("resolutions".to_owned())
        .or_insert_with(|| toml::Value::Table(toml::Table::new()))
        .as_table_mut()
        .ok_or("cdt.lock [resolutions] must be a table")?
        .insert(key, resolution);
    Ok(())
}

fn graph(packages: &[Manifest]) -> toml::Value {
    toml::Value::Array(
        packages
            .iter()
            .enumerate()
            .map(|(id, package)| {
                let edges = package.dependencies.iter().map(|dep| {
                    let target = packages.iter().position(|p| p.root == dep.root).unwrap();
                    (
                        dep.alias.clone(),
                        toml::Value::Table(toml::Table::from_iter([
                            ("package".to_owned(), toml::Value::Integer(target as i64)),
                            ("origin".to_owned(), toml::Value::String(dep.origin.clone())),
                            (
                                "conditions".to_owned(),
                                toml::Value::Table(toml::Table::from_iter(
                                    dep.conditions.iter().map(|(key, value)| {
                                        (key.clone(), toml::Value::String(value.clone()))
                                    }),
                                )),
                            ),
                        ])),
                    )
                });
                toml::Value::Table(toml::Table::from_iter([
                    ("id".to_owned(), toml::Value::Integer(id as i64)),
                    (
                        "edition".to_owned(),
                        toml::Value::Integer(i64::from(package.edition)),
                    ),
                    (
                        "dependencies".to_owned(),
                        toml::Value::Table(toml::Table::from_iter(edges)),
                    ),
                ]))
            })
            .collect(),
    )
}

pub struct Update {
    path: PathBuf,
    key: String,
    resolution: toml::Value,
    manifest: Vec<u8>,
    installs: Option<toml::Value>,
}

impl Update {
    pub fn write(self) -> Result<(), String> {
        let parent = self.path.parent().unwrap();
        let _lease = Lease::acquire(parent)?;
        if fs::read(parent.join("cdt.toml")).map_err(|error| error.to_string())? != self.manifest {
            return Err("cdt.toml changed during the build; run cdt again".into());
        }
        self.replace(parent)
    }

    fn replace(&self, parent: &Path) -> Result<(), String> {
        let mut lock = match fs::read_to_string(&self.path) {
            Ok(source) => source
                .parse::<toml::Table>()
                .map_err(|error| error.to_string())?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => toml::Table::new(),
            Err(error) => return Err(error.to_string()),
        };
        if lock.get("installs") != self.installs.as_ref() {
            return Err("installed dependencies changed during the build; run cdt again".into());
        }
        set(&mut lock, self.key.clone(), self.resolution.clone())?;
        let scratch = Scratch::new(parent).map_err(|error| error.to_string())?;
        let temp = scratch.path().join("cdt.lock");
        fs::write(&temp, lock.to_string())
            .and_then(|()| fs::rename(&temp, &self.path))
            .map_err(|error| format!("cannot write {}: {error}", self.path.display()))
    }
}

pub(super) struct Lease(PathBuf);

impl Lease {
    pub fn acquire(parent: &Path) -> Result<Self, String> {
        let lease = parent.join(".cdt.lock-write");
        for _ in 0..100 {
            match fs::create_dir(&lease) {
                Ok(()) => return Ok(Self(lease)),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                Err(error) => return Err(format!("cannot lock {}: {error}", parent.display())),
            }
        }
        Err(format!("another process is updating {}", parent.display()))
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        let _ = fs::remove_dir(&self.0);
    }
}
