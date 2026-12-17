use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use serde_json::Value;

use super::cargo_command;

pub struct RustProject {
    root: PathBuf,
    manifest: toml::Table,
    metadata: Value,
    package: String,
}

fn capture(command: &mut Command, operation: &str) -> Result<Vec<u8>, String> {
    let result = command
        .output()
        .map_err(|error| format!("{operation}: {error}"))?;
    if result.status.success() {
        Ok(result.stdout)
    } else {
        Err(format!(
            "{operation} failed:\n{}",
            String::from_utf8_lossy(&result.stderr).trim_end()
        ))
    }
}

pub fn add(arguments: Vec<std::ffi::OsString>) -> Result<(), String> {
    let current = std::env::current_dir().map_err(|e| e.to_string())?;
    let root = crate::packages::project_root(&current);
    let path = root.join("Cargo.toml");
    if !path.exists() {
        let support = root.join(".cdt-rust");
        fs::create_dir_all(&support).map_err(|e| e.to_string())?;
        fs::write(
            support.join("lib.rs"),
            "// Cargo dependency anchor for this C∆ project.\n",
        )
        .map_err(|e| e.to_string())?;
        fs::write(&path, "[package]\nname = \"cdt_foreign_dependencies\"\nversion = \"0.0.0\"\nedition = \"2024\"\npublish = false\n\n[lib]\npath = \".cdt-rust/lib.rs\"\n")
            .map_err(|e| e.to_string())?;
    }
    let status = cargo_command()
        .current_dir(&root)
        .arg("add")
        .args(arguments)
        .status()
        .map_err(|e| format!("could not run Cargo add: {e}"))?;
    if !status.success() {
        return Err(format!("Cargo add failed ({status})"));
    }
    let status = cargo_command()
        .current_dir(root)
        .args(["fetch", "--locked"])
        .status()
        .map_err(|error| format!("could not run Cargo fetch: {error}"))?;
    if !status.success() {
        return Err(format!("Cargo fetch failed ({status})"));
    }
    Ok(())
}

fn table(path: &Path) -> Result<toml::Table, String> {
    fs::read_to_string(path)
        .map_err(|error| format!("{}: {error}", path.display()))?
        .parse()
        .map_err(|error| format!("{}: {error}", path.display()))
}

impl RustProject {
    pub fn open(root: &Path, target: &str, strict: bool) -> Result<Self, String> {
        let path = root.join("Cargo.toml");
        let manifest = table(&path)?;
        let metadata: Value = serde_json::from_slice(&capture(
            cargo_command().current_dir(root).args([
                "metadata",
                "--locked",
                "--offline",
                "--format-version",
                "1",
                "--filter-platform",
                target,
            ]),
            "Cargo dependency resolution (run cargo add or cargo fetch first)",
        )?)
        .map_err(|error| error.to_string())?;
        let package = metadata["packages"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|package| {
                package["manifest_path"]
                    .as_str()
                    .is_some_and(|p| Path::new(p) == path)
            })
            .and_then(|package| package["id"].as_str())
            .ok_or("the project's Cargo.toml must define a Cargo package")?
            .to_owned();
        if strict {
            let scanned = super::rustdoc::audit(&metadata, &package)?;
            if !scanned.is_empty() {
                let scratch = crate::driver::scratch::Scratch::new(&std::env::temp_dir())
                    .map_err(|error| error.to_string())?;
                for id in scanned {
                    let expanded = capture(
                        cargo_command()
                            .current_dir(root)
                            .env("RUSTC_BOOTSTRAP", "1")
                            .args([
                                "rustc",
                                "--offline",
                                "--locked",
                                "--lib",
                                "-p",
                                &id,
                                "--target",
                                target,
                                "--target-dir",
                            ])
                            .arg(scratch.path())
                            .args(["--", "-Zunpretty=expanded"]),
                        &format!("--deny-unsafe inspecting expanded Rust in {id}"),
                    )?;
                    super::rustdoc::audit_expansion(&id, &expanded)?;
                }
            }
        }
        Ok(Self {
            root: root.into(),
            manifest,
            metadata,
            package,
        })
    }

    pub fn document(&self, alias: &str, target: &str) -> Result<Value, String> {
        let nodes = self.metadata["resolve"]["nodes"]
            .as_array()
            .ok_or("Cargo metadata omitted dependency nodes")?;
        let root = nodes
            .iter()
            .find(|node| node["id"] == self.package)
            .ok_or("Cargo metadata omitted the root package")?;
        let id = root["deps"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|dependency| {
                dependency["name"]
                    .as_str()
                    .is_some_and(|name| name.replace('-', "_") == alias)
            })
            .and_then(|dependency| dependency["pkg"].as_str())
            .ok_or_else(|| format!("Cargo.toml has no active Rust dependency alias '{alias}'"))?;
        let package = self.metadata["packages"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|package| package["id"] == id)
            .ok_or("Cargo metadata omitted a resolved package")?;
        let library = package["targets"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|target| {
                target["kind"]
                    .as_array()
                    .is_some_and(|kinds| kinds.iter().any(|kind| kind == "lib" || kind == "rlib"))
            })
            .and_then(|target| target["name"].as_str())
            .ok_or("Rust dependency has no public library target")?;
        let scratch = crate::driver::scratch::Scratch::new(&std::env::temp_dir())
            .map_err(|e| e.to_string())?;
        capture(
            cargo_command()
                .current_dir(&self.root)
                .env("RUSTC_BOOTSTRAP", "1")
                .args([
                    "rustdoc",
                    "--offline",
                    "--locked",
                    "--lib",
                    "-p",
                    id,
                    "--target",
                    target,
                    "--target-dir",
                ])
                .arg(scratch.path())
                .args(["--", "-Z", "unstable-options", "--output-format", "json"]),
            "Rust public API discovery",
        )?;
        let json = fs::read(
            scratch
                .path()
                .join(target)
                .join("doc")
                .join(format!("{library}.json")),
        )
        .map_err(|e| format!("could not load discovered Rust API: {e}"))?;
        serde_json::from_slice(&json).map_err(|error| format!("invalid rustdoc JSON: {error}"))
    }

    pub fn configure(&self, manifest: &mut toml::Table, root: &Path) -> Result<(), String> {
        for key in [
            "dependencies",
            "dev-dependencies",
            "build-dependencies",
            "target",
            "patch",
            "replace",
        ] {
            if let Some(value) = self.manifest.get(key) {
                let mut value = value.clone();
                absolute_paths(&mut value, &self.root);
                merge(
                    manifest
                        .entry(key.to_owned())
                        .or_insert_with(|| toml::Value::Table(toml::Table::new())),
                    value,
                );
            }
        }
        if let Some(features) = self.manifest.get("features") {
            manifest.insert("features".into(), features.clone());
        }
        let own = self.manifest["package"].as_table().unwrap();
        let package = manifest.get_mut("package").unwrap().as_table_mut().unwrap();
        for name in ["name", "version"] {
            package.insert(name.into(), own[name].clone());
        }
        let mut application = toml::Table::new();
        application.insert("name".into(), "cdt_program".into());
        application.insert("path".into(), "src/main.rs".into());
        manifest.insert(
            "bin".into(),
            toml::Value::Array(vec![toml::Value::Table(application)]),
        );
        fs::copy(self.root.join("Cargo.lock"), root.join("Cargo.lock"))
            .map_err(|e| e.to_string())?;
        if let Some(config) = [
            self.root.join(".cargo/config.toml"),
            self.root.join(".cargo/config"),
        ]
        .into_iter()
        .find(|path| path.is_file())
        {
            let mut config = toml::Value::Table(table(&config)?);
            absolute_paths(&mut config, &self.root);
            fs::create_dir_all(root.join(".cargo")).map_err(|e| e.to_string())?;
            fs::write(
                root.join(".cargo/config.toml"),
                toml::to_string(&config).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
        }
        fs::write(
            root.join("Cargo.toml"),
            toml::to_string(manifest).map_err(|error| error.to_string())?,
        )
        .map_err(|error| error.to_string())?;
        capture(
            cargo_command().current_dir(root).args([
                "metadata",
                "--offline",
                "--format-version",
                "1",
            ]),
            "preparing generated Rust dependency lock",
        )?;
        Ok(())
    }
}

fn merge(destination: &mut toml::Value, source: toml::Value) {
    match (destination, source) {
        (toml::Value::Table(destination), toml::Value::Table(source)) => {
            for (key, value) in source {
                if let Some(existing) = destination.get_mut(&key) {
                    merge(existing, value);
                } else {
                    destination.insert(key, value);
                }
            }
        }
        (destination, source) => *destination = source,
    }
}

fn absolute_paths(value: &mut toml::Value, root: &Path) {
    if let Some(table) = value.as_table_mut() {
        for (key, value) in table {
            if matches!(key.as_str(), "path" | "directory" | "local-registry")
                && let Some(path) = value.as_str()
                && !Path::new(path).is_absolute()
            {
                *value = root.join(path).to_string_lossy().into_owned().into();
            } else {
                absolute_paths(value, root);
            }
        }
    }
}
