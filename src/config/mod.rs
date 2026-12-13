use std::{collections::BTreeMap, fs, path::Path};

use crate::cli::Options;

pub fn flags(options: &Options) -> Result<BTreeMap<String, bool>, String> {
    let root = options.input.parent().unwrap_or_else(|| Path::new("."));
    let absolute = if root.as_os_str().is_empty() {
        Path::new(".")
    } else {
        root
    }
    .canonicalize()
    .map_err(|error| format!("cannot resolve input directory: {error}"))?;
    let manifest = absolute
        .ancestors()
        .map(|parent| parent.join("cdt.toml"))
        .find(|path| path.is_file());
    let mut flags = BTreeMap::new();
    let builtins = [
        ("__WIN32__", false),
        ("__UNIX__", true),
        ("__DEBUG__", !options.release),
        ("__RELEASE__", options.release),
    ];
    if let Some(manifest) = manifest {
        let text = fs::read_to_string(&manifest)
            .map_err(|error| format!("{}: {error}", manifest.display()))?;
        let root = text
            .parse::<toml::Table>()
            .map_err(|error| format!("{}: {error}", manifest.display()))?;
        if let Some(configured) = root.get("cfg") {
            let table = configured
                .as_table()
                .ok_or("[cfg] must be a table of Boolean flags")?;
            for (name, value) in table {
                if !valid_name(name) || builtins.iter().any(|(builtin, _)| *builtin == name) {
                    return Err(format!("invalid or reserved configuration flag '{name}'"));
                }
                let value = value
                    .as_bool()
                    .ok_or_else(|| format!("configuration flag '{name}' must be Boolean"))?;
                flags.insert(name.clone(), value);
            }
        }
    }
    flags.extend(options.flags.clone());
    flags.extend(builtins.map(|(name, value)| (name.to_owned(), value)));
    Ok(flags)
}

pub fn valid_name(name: &str) -> bool {
    if matches!(name, "true" | "false" | "defined") {
        return false;
    }
    let mut bytes = name.bytes();
    bytes
        .next()
        .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
}
