use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use crate::{cli::Options, config::valid_name};

use super::git;

pub struct Manifest {
    pub root: PathBuf,
    pub source: PathBuf,
    pub edition: u16,
    pub flags: BTreeMap<String, bool>,
    pub dependencies: Vec<Dependency>,
}

pub struct Dependency {
    pub alias: String,
    pub origin: String,
    pub root: PathBuf,
    pub conditions: BTreeMap<String, String>,
}

pub fn find(directory: &Path) -> Option<PathBuf> {
    directory
        .ancestors()
        .map(|path| path.join("cdt.toml"))
        .find(|path| path.is_file())
}

pub fn read(path: &Path) -> Result<toml::Table, String> {
    let source =
        fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    source
        .parse()
        .map_err(|error| format!("{}: {error}", path.display()))
}

pub fn default_entry() -> Result<PathBuf, String> {
    let directory = std::env::current_dir().map_err(|error| error.to_string())?;
    let manifest =
        find(&directory).ok_or("an input file is required when no cdt.toml is visible")?;
    let table = read(&manifest)?;
    let explicit = table
        .get("package")
        .and_then(toml::Value::as_table)
        .and_then(|package| package.get("entry"));
    let root = manifest.parent().unwrap();
    let entry = if let Some(value) = explicit {
        value
            .as_str()
            .ok_or("[package].entry must be a relative file path")?
    } else if root.join("src/main.cdt").is_file() {
        "src/main.cdt"
    } else {
        "main.cdt"
    };
    confined(root, entry)
}

pub fn confined(root: &Path, path: &str) -> Result<PathBuf, String> {
    let resolved = root
        .join(path)
        .canonicalize()
        .map_err(|error| format!("cannot resolve '{}': {error}", root.join(path).display()))?;
    if Path::new(path).is_absolute() || !resolved.starts_with(root) {
        return Err(format!("path '{path}' must stay inside its package"));
    }
    Ok(resolved)
}

pub fn load(
    root: PathBuf,
    table: &toml::Table,
    options: &Options,
    entry: bool,
    workspace: &Path,
) -> Result<Manifest, String> {
    let package = section(table, "package")?;
    let declared_edition = package
        .and_then(|table| table.get("standard"))
        .map(|value| {
            value
                .as_integer()
                .and_then(|n| u16::try_from(n).ok())
                .ok_or("package standard must be a year")
        })
        .transpose()?;
    let edition = if entry {
        options.edition.or(declared_edition)
    } else {
        declared_edition
    }
    .unwrap_or(2027);
    if edition != 2027 {
        return Err(format!(
            "{}: unsupported standard {edition}; cdt supports 2027",
            root.join("cdt.toml").display()
        ));
    }
    let source = if let Some(value) = package.and_then(|package| package.get("source")) {
        confined(
            &root,
            value
                .as_str()
                .ok_or("[package].source must be a relative directory")?,
        )?
    } else if root.join("src").is_dir() {
        confined(&root, "src")?
    } else {
        root.clone()
    };
    if !source.is_dir() {
        return Err("package source root must be a directory".into());
    }
    let mut flags = BTreeMap::new();
    let builtins = [
        ("__WIN32__", false),
        ("__UNIX__", true),
        ("__DEBUG__", !options.release),
        ("__RELEASE__", options.release),
    ];
    if let Some(configured) = section(table, "cfg")? {
        for (name, value) in configured {
            if !valid_name(name) || builtins.iter().any(|(builtin, _)| *builtin == name) {
                return Err(format!("invalid or reserved configuration flag '{name}'"));
            }
            flags.insert(
                name.clone(),
                value
                    .as_bool()
                    .ok_or_else(|| format!("configuration flag '{name}' must be Boolean"))?,
            );
        }
    }
    if entry {
        flags.extend(options.flags.clone());
    }
    flags.extend(builtins.map(|(name, value)| (name.to_owned(), value)));
    let mut dependencies = Vec::new();
    if let Some(cdelta) = section(table, "dependencies")?
        .map(|deps| section(deps, "cdelta"))
        .transpose()?
        .flatten()
    {
        for (alias, value) in cdelta {
            if !valid_name(alias) {
                return Err(format!("invalid dependency alias '{alias}'"));
            }
            let spec = value
                .as_table()
                .ok_or_else(|| format!("dependency '{alias}' must be a table"))?;
            let active = match optional_string(spec, "profile")? {
                Some("release") => options.release,
                Some("debug") => !options.release,
                Some(profile) => {
                    return Err(format!(
                        "unknown profile '{profile}' for dependency '{alias}'"
                    ));
                }
                None => true,
            };
            let target = options
                .target
                .clone()
                .unwrap_or_else(crate::cli::native_linux_target);
            let for_target = optional_string(spec, "target")?.is_none_or(|value| value == target);
            let for_flag = if let Some(flag) = optional_string(spec, "cfg")? {
                let name = flag.strip_prefix('!').unwrap_or(flag);
                let value = flags
                    .get(name)
                    .ok_or_else(|| format!("unknown dependency flag '{name}'"))?;
                *value != flag.starts_with('!')
            } else {
                true
            };
            if !active || !for_target || !for_flag {
                continue;
            }
            let (origin, path) = match (
                optional_string(spec, "path")?,
                optional_string(spec, "git")?,
                optional_string(spec, "rev")?,
            ) {
                (Some(path), None, None) if !Path::new(path).is_absolute() => {
                    let result = root
                        .join(path)
                        .canonicalize()
                        .map_err(|error| format!("cannot resolve dependency '{alias}': {error}"))?;
                    (format!("path:{path}"), result)
                }
                (None, Some(url), Some(revision)) => {
                    let repository = if url.starts_with("./") || url.starts_with("../") {
                        root.join(url)
                            .canonicalize()
                            .map_err(|error| format!("cannot resolve Git origin '{url}': {error}"))?
                            .into_os_string()
                            .into_string()
                            .map_err(|_| "Git origins must be UTF-8")?
                    } else {
                        url.to_owned()
                    };
                    (
                        format!("git:{url}@{revision}"),
                        git::checkout(workspace, &repository, revision)?,
                    )
                }
                _ => {
                    return Err(format!(
                        "dependency '{alias}' requires a relative path or a Git origin and full rev"
                    ));
                }
            };
            if !path.join("cdt.toml").is_file() {
                return Err(format!("dependency '{alias}' lacks a cdt.toml manifest"));
            }
            dependencies.push(Dependency {
                alias: alias.clone(),
                origin,
                root: path,
                conditions: ["profile", "target", "cfg"]
                    .into_iter()
                    .filter_map(|name| {
                        spec.get(name)
                            .and_then(toml::Value::as_str)
                            .map(|value| (name.into(), value.into()))
                    })
                    .collect(),
            });
        }
    }
    dependencies.sort_by(|left, right| left.alias.cmp(&right.alias));
    Ok(Manifest {
        root,
        source,
        edition,
        flags,
        dependencies,
    })
}

fn section<'a>(table: &'a toml::Table, name: &str) -> Result<Option<&'a toml::Table>, String> {
    table
        .get(name)
        .map(|value| {
            value
                .as_table()
                .ok_or_else(|| format!("[{name}] must be a table"))
        })
        .transpose()
}

fn optional_string<'a>(table: &'a toml::Table, name: &str) -> Result<Option<&'a str>, String> {
    table
        .get(name)
        .map(|value| {
            value
                .as_str()
                .ok_or_else(|| format!("'{name}' must be a string"))
        })
        .transpose()
}
