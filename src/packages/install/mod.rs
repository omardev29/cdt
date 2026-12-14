mod transaction;
mod vendor;

use std::{
    env, fs,
    path::{Path, PathBuf},
};

use crate::{cli::Install, config::valid_name, driver::scratch::Scratch};

use super::{git, lock, manifest};

use transaction::Transaction;

pub fn install(command: &Install) -> Result<(), String> {
    let current = env::current_dir().map_err(|error| error.to_string())?;
    let manifest_path =
        manifest::find(&current).ok_or("cdt add and vendor require a project with cdt.toml")?;
    let root = manifest_path.parent().unwrap();
    let _lease = lock::Lease::acquire(root)?;
    let source = origin(&current, &command.source)?;
    let mut application = manifest::read(&manifest_path)?;
    let lock_path = root.join("cdt.lock");
    let mut lockfile = match fs::read_to_string(&lock_path) {
        Ok(source) => source
            .parse::<toml::Table>()
            .map_err(|error| format!("invalid cdt.lock: {error}"))?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => toml::Table::new(),
        Err(error) => return Err(format!("cannot read cdt.lock: {error}")),
    };
    let installs = table(&mut lockfile, "installs")?;
    let prior = if let Some(alias) = &command.alias {
        installs.get(alias).map(|value| (alias.as_str(), value))
    } else {
        let mut matches = installs.iter().filter(|(_, row)| {
            row.get("git").and_then(toml::Value::as_str) == Some(source.as_str())
        });
        let first = matches.next().map(|(alias, row)| (alias.as_str(), row));
        if matches.next().is_some() {
            return Err("this origin has multiple aliases; choose one with --as".into());
        }
        first
    };
    let mode = if command.vendor { "vendor" } else { "add" };
    let prior = prior
        .map(|(alias, row)| {
            let row = row
                .as_table()
                .ok_or("invalid installed dependency record")?;
            if required(row, "git")? != source || required(row, "mode")? != mode {
                return Err("alias is installed with a different origin or mode".to_owned());
            }
            Ok((alias.to_owned(), row.clone()))
        })
        .transpose()?;
    let revision = if let Some(revision) = &command.revision {
        git::validate_revision(revision)?;
        revision.to_ascii_lowercase()
    } else if let Some((_, record)) = &prior {
        required(record, "rev")?.to_owned()
    } else {
        git::default_revision(root, &source)?
    };
    let mut cached = None;
    let alias = if let Some(alias) = command
        .alias
        .as_ref()
        .or_else(|| prior.as_ref().map(|(alias, _)| alias))
    {
        alias.clone()
    } else {
        let checkout = git::checkout(root, &source, &revision)?;
        let metadata = manifest::read(&checkout.join("cdt.toml"))?;
        let name = manifest::section(&metadata, "package")?
            .map(|package| manifest::optional_string(package, "name"))
            .transpose()?
            .flatten();
        let fallback = source
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .unwrap_or(&source)
            .trim_end_matches(".git");
        let alias = name.unwrap_or(fallback).to_owned();
        cached = Some(checkout);
        alias
    };
    if !valid_name(&alias) || matches!(alias.as_str(), "std" | "rust" | "c") {
        return Err(format!(
            "invalid dependency alias '{alias}'; use --as with a C∆ identifier"
        ));
    }
    let dependencies = table(table(&mut application, "dependencies")?, "cdelta")?;
    let mut row = dependencies
        .get(&alias)
        .and_then(toml::Value::as_table)
        .cloned()
        .unwrap_or_default();
    if let Some((_, record)) = &prior {
        let old_rev = required(record, "rev")?;
        let expected = dependency(mode, &alias, &source, old_rev);
        if expected
            .iter()
            .any(|(key, value)| row.get(key) != Some(value))
            || (command.vendor && (row.contains_key("git") || row.contains_key("rev")))
            || (!command.vendor && row.contains_key("path"))
        {
            return Err(format!("manifest entry '{alias}' differs from cdt.lock"));
        }
        if command.vendor {
            vendor::verify(root, record)?;
        }
        if revision == old_rev {
            println!("{alias} is already installed at {revision}");
            return Ok(());
        }
    } else if dependencies.contains_key(&alias) {
        return Err(format!("dependency alias '{alias}' is already in use"));
    }
    let checkout = cached.map_or_else(|| git::checkout(root, &source, &revision), Ok)?;
    manifest::read(&checkout.join("cdt.toml"))?;
    row.extend(dependency(mode, &alias, &source, &revision));
    dependencies.insert(alias.clone(), row.into());
    let stage = Scratch::new(root).map_err(|error| format!("cannot stage dependency: {error}"))?;
    let staged_vendor = stage.path().join("vendor");
    let trees = if command.vendor {
        vendor::stage(root, &staged_vendor, &alias, &checkout, &source, &revision)?
    } else {
        toml::Table::new()
    };

    let record = toml::Table::from_iter([
        ("git".to_owned(), source.clone().into()),
        ("rev".to_owned(), revision.clone().into()),
        ("mode".to_owned(), mode.into()),
        ("trees".to_owned(), trees.clone().into()),
    ]);
    table(&mut lockfile, "installs")?.insert(alias.clone(), record.into());
    // Existing configurations are stale when the dependency graph changes.
    lockfile.remove("resolutions");
    super::validate_install(
        root,
        &application,
        command.vendor.then_some(staged_vendor.as_path()),
        &alias,
        &mut lockfile,
    )?;
    let staged_manifest = stage.path().join("cdt.toml");
    let staged_lock = stage.path().join("cdt.lock");
    fs::write(&staged_manifest, application.to_string())
        .and_then(|()| fs::write(&staged_lock, lockfile.to_string()))
        .map_err(|error| format!("cannot write staged package metadata: {error}"))?;
    let mut transaction = Transaction::new(stage.path());
    if command.vendor {
        let final_vendor = root.join("vendor");
        transaction.directory(&final_vendor)?;
        if trees.keys().any(|path| path.starts_with(".cdt/")) {
            transaction.directory(&final_vendor.join(".cdt"))?;
        }
        for (path, digest) in &trees {
            let destination = final_vendor.join(path);
            if path != &alias && destination.exists() {
                if vendor::digest(&destination)? != digest.as_str().unwrap() {
                    return Err(format!(
                        "vendored dependency '{}' conflicts with installed contents",
                        destination.display()
                    ));
                }
                continue;
            }
            transaction.replace(
                &staged_vendor.join(path),
                &destination,
                path == &alias && prior.is_some(),
            )?;
        }
    }
    transaction.replace(&staged_lock, &lock_path, true)?;
    transaction.replace(&staged_manifest, &manifest_path, true)?;
    transaction.commit();
    println!("Installed {alias} at {revision} with cdt {mode}");
    Ok(())
}

pub(super) fn required<'a>(row: &'a toml::Table, key: &str) -> Result<&'a str, String> {
    manifest::optional_string(row, key)?
        .ok_or_else(|| format!("missing '{key}' in package metadata"))
}

fn dependency(mode: &str, alias: &str, source: &str, rev: &str) -> toml::Table {
    if mode == "vendor" {
        toml::Table::from_iter([("path".to_owned(), format!("vendor/{alias}").into())])
    } else {
        toml::Table::from_iter([
            ("git".to_owned(), source.into()),
            ("rev".to_owned(), rev.into()),
        ])
    }
}

fn table<'a>(parent: &'a mut toml::Table, key: &str) -> Result<&'a mut toml::Table, String> {
    parent
        .entry(key.to_owned())
        .or_insert_with(|| toml::Table::new().into())
        .as_table_mut()
        .ok_or_else(|| format!("[{key}] must be a table"))
}

fn origin(current: &Path, source: &str) -> Result<String, String> {
    let local = PathBuf::from(source);
    if local.is_absolute() || source.starts_with("./") || source.starts_with("../") {
        return current
            .join(local)
            .canonicalize()
            .map_err(|error| format!("cannot resolve Git repository: {error}"))?
            .into_os_string()
            .into_string()
            .map_err(|_| "Git repository path must be UTF-8".into());
    }
    if source.contains("://") || source.contains('@') {
        return Ok(source.into());
    }
    let pair = source.split_once('/').filter(|(owner, repo)| {
        [owner, repo].into_iter().all(|part| {
            !part.is_empty()
                && *part != "."
                && *part != ".."
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
        })
    });
    if pair.is_some() {
        Ok(format!("https://github.com/{source}"))
    } else {
        Err("expected a Git URL, local repository path, or GitHub owner/repository".into())
    }
}
