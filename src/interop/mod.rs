mod cargo;
mod native;
mod rustdoc;

use std::{collections::BTreeMap, path::Path};

use crate::ir::{Type, UseMode};

use cargo::RustProject;
pub use cargo::add;
pub use native::NativeProject;

#[derive(Clone, Debug)]
pub struct Signature {
    pub rust_path: String,
    pub parameters: Vec<(Type, UseMode)>,
    pub result: Type,
    pub map_error: bool,
    pub receiver: bool,
}

#[derive(Default)]
pub struct Catalog {
    pub types: Vec<String>,
    symbols: BTreeMap<String, Result<Signature, String>>,
    pub project: Option<RustProject>,
    pub native: Option<NativeProject>,
    inspected: BTreeMap<String, Vec<String>>,
}

impl Catalog {
    pub fn audit_rust(&self, root: &Path, target: &str) -> Result<(), String> {
        if self.project.is_none() && root.join("Cargo.toml").is_file() {
            RustProject::open(root, target, true)?;
        }
        Ok(())
    }

    pub fn get(&self, alias: &str) -> Option<&Result<Signature, String>> {
        self.symbols.get(alias)
    }

    pub fn method(&self, id: usize, name: &str) -> Option<&Result<Signature, String>> {
        let path = self
            .types
            .get(id)?
            .trim_start_matches("::")
            .replace("::", ".")
            .replace("r#", "");
        self.get(&format!("#foreign.rust.{path}.{name}"))
    }

    pub fn import_rust(
        &mut self,
        root: &Path,
        parts: &[String],
        target: &str,
        strict: bool,
    ) -> Result<Vec<(String, String)>, String> {
        let Some((alias, path)) = parts.split_first() else {
            return Err("a Rust import needs a Cargo dependency alias".into());
        };
        if !self.inspected.contains_key(alias) {
            if self.project.is_none() {
                self.project = Some(RustProject::open(root, target, strict)?);
            }
            let doc = self.project.as_ref().unwrap().document(alias, target)?;
            let symbols = rustdoc::discover(self, alias, &doc)?;
            self.inspected.insert(alias.clone(), symbols);
        }
        let requested = path.join(".");
        let prefix = format!("{requested}.");
        let matches = self.inspected[alias]
            .iter()
            .filter_map(|symbol| {
                let suffix = if requested.is_empty() {
                    symbol.as_str()
                } else if symbol == &requested {
                    ""
                } else {
                    symbol.strip_prefix(&prefix)?
                };
                Some((suffix.to_owned(), format!("#foreign.rust.{alias}.{symbol}")))
            })
            .collect::<Vec<_>>();
        if matches.is_empty() {
            Err(format!(
                "Rust dependency '{alias}' has no reachable public export '{requested}'"
            ))
        } else {
            Ok(matches)
        }
    }

    fn opaque(&mut self, rust_path: String) -> usize {
        if let Some(id) = self.types.iter().position(|name| *name == rust_path) {
            id
        } else {
            let id = self.types.len();
            self.types.push(rust_path);
            id
        }
    }
}

pub fn cargo_command() -> std::process::Command {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    std::process::Command::new(cargo)
}
