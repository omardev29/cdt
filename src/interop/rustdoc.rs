use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::Path,
};

use serde_json::Value;

use super::{Catalog, Signature};
use crate::ir::{StdError, Type, UseMode};

struct Discovery<'a> {
    catalog: &'a mut Catalog,
    document: &'a Value,
    alias: &'a str,
    entries: Vec<(String, Value)>,
    opaque: BTreeMap<u64, usize>,
    symbols: Vec<String>,
}

pub fn discover(catalog: &mut Catalog, alias: &str, doc: &Value) -> Result<Vec<String>, String> {
    if doc["format_version"].as_u64() != Some(61) {
        return Err(format!(
            "unsupported rustdoc JSON schema {}; use the pinned toolchain",
            doc["format_version"]
        ));
    }
    let mut discovery = Discovery {
        catalog,
        document: doc,
        alias,
        entries: Vec::new(),
        opaque: BTreeMap::new(),
        symbols: Vec::new(),
    };
    discovery.walk(
        doc["root"]
            .as_u64()
            .ok_or("rustdoc omitted its root module")?,
        "",
        &mut HashSet::new(),
    );
    for (name, value) in &discovery.entries {
        if value["inner"]["struct"]["generics"]["params"]
            .as_array()
            .is_some_and(Vec::is_empty)
        {
            let path = discovery.rust_path(name);
            let id = discovery.catalog.opaque(path);
            if let Some(item) = value["id"].as_u64() {
                discovery.opaque.entry(item).or_insert(id);
            }
        }
    }
    for (name, value) in std::mem::take(&mut discovery.entries) {
        let inner = &value["inner"];
        if let Some(function) = inner.get("function") {
            discovery.register(&name, function, None);
        }
        let Some(impls) = inner["struct"]["impls"].as_array() else {
            continue;
        };
        let Some(&id) = value["id"]
            .as_u64()
            .and_then(|id| discovery.opaque.get(&id))
        else {
            continue;
        };
        for implementation in impls {
            let inherent = &doc["index"][implementation.to_string()]["inner"]["impl"];
            if !inherent["trait"].is_null()
                || !inherent["generics"]["params"]
                    .as_array()
                    .is_some_and(Vec::is_empty)
            {
                continue;
            }
            for item in inherent["items"].as_array().into_iter().flatten() {
                let item = &doc["index"][item.to_string()];
                if item["visibility"] == "public"
                    && let (Some(method), Some(function)) =
                        (item["name"].as_str(), item["inner"].get("function"))
                {
                    discovery.register(&format!("{name}.{method}"), function, Some(id));
                }
            }
        }
    }
    Ok(discovery.symbols)
}

impl Discovery<'_> {
    fn walk(&mut self, id: u64, prefix: &str, active: &mut HashSet<u64>) {
        if !active.insert(id) {
            return;
        }
        let module = &self.document["index"][id.to_string()]["inner"]["module"];
        for child in module["items"].as_array().into_iter().flatten() {
            let item = &self.document["index"][child.to_string()];
            if item["visibility"] != "public" {
                continue;
            }
            let reexport = &item["inner"]["use"];
            if let Some(id) = reexport["id"].as_u64() {
                if reexport["is_glob"] == true {
                    self.walk(id, prefix, active);
                } else if let Some(name) = reexport["name"].as_str() {
                    self.record(id, prefix, name, active);
                }
            } else if let (Some(id), Some(name)) = (child.as_u64(), item["name"].as_str()) {
                self.record(id, prefix, name, active);
            }
        }
        active.remove(&id);
    }

    fn record(&mut self, id: u64, prefix: &str, name: &str, active: &mut HashSet<u64>) {
        let path = if prefix.is_empty() {
            name.to_owned()
        } else {
            format!("{prefix}.{name}")
        };
        let item = &self.document["index"][id.to_string()];
        if item["inner"].get("module").is_some() {
            self.walk(id, &path, active);
        } else if !item.is_null() {
            self.entries.push((path, item.clone()));
        }
    }

    fn rust_path(&self, name: &str) -> String {
        format!(
            "::{}::{}",
            self.alias,
            name.split('.')
                .map(|piece| format!("r#{piece}"))
                .collect::<Vec<_>>()
                .join("::")
        )
    }

    fn register(&mut self, name: &str, function: &Value, owner: Option<usize>) {
        let signature = self.signature(name, function, owner);
        let canonical = format!("#foreign.rust.{}.{name}", self.alias);
        if self.catalog.symbols.insert(canonical, signature).is_none() {
            self.symbols.push(name.to_owned());
        }
    }

    fn signature(
        &self,
        name: &str,
        function: &Value,
        owner: Option<usize>,
    ) -> Result<Signature, String> {
        let header = &function["header"];
        let sig = &function["sig"];
        let unsupported = |why: &str| {
            format!(
                "Rust symbol '{}.{name}' needs an adapter because {why}",
                self.alias
            )
        };
        if header["is_unsafe"] == true || header["is_async"] == true || sig["is_c_variadic"] == true
        {
            return Err(unsupported("it is unsafe, async or variadic"));
        }
        if !function["generics"]["params"]
            .as_array()
            .is_some_and(Vec::is_empty)
            || !function["generics"]["where_predicates"]
                .as_array()
                .is_some_and(Vec::is_empty)
        {
            return Err(unsupported(
                "its signature has unresolved generic parameters",
            ));
        }
        let mut parameters = Vec::new();
        let mut receiver = false;
        for input in sig["inputs"].as_array().into_iter().flatten() {
            receiver |= input[0] == "self";
            let raw = &input[1];
            let (ty, mode) = if let Some(reference) = raw.get("borrowed_ref") {
                let ty = self.ty(&reference["type"], owner)?;
                if !matches!(ty, Type::Str | Type::Slice(_) | Type::Foreign(_)) {
                    return Err(unsupported("its borrowed parameter layout is unsupported"));
                }
                let mode = if reference["is_mutable"] == true {
                    if !matches!(ty, Type::Foreign(_)) {
                        return Err(unsupported("its mutable borrow needs an adapter"));
                    }
                    UseMode::Modify
                } else {
                    UseMode::Read
                };
                (ty, mode)
            } else {
                (self.ty(raw, owner)?, UseMode::Consume)
            };
            if matches!(ty, Type::Void | Type::Result(..)) {
                return Err(unsupported(
                    "its argument type requires a Rust value adapter",
                ));
            }
            parameters.push((ty, mode));
        }
        let output = &sig["output"];
        let result = if output.is_null() {
            Type::Void
        } else {
            self.ty(output, owner)?
        };
        if matches!(result, Type::Str | Type::Slice(_)) || output.get("borrowed_ref").is_some() {
            return Err(unsupported("its returned borrow needs a lifetime contract"));
        }
        Ok(Signature {
            rust_path: self.rust_path(name),
            parameters,
            result,
            receiver,
            map_error: matches!(
                result,
                Type::Result(_, crate::ir::Atom::StdError(StdError::Foreign))
            ),
        })
    }

    fn ty(&self, raw: &Value, owner: Option<usize>) -> Result<Type, String> {
        if let Some(name) = raw["primitive"].as_str() {
            return match name {
                "str" => Ok(Type::Str),
                "bool" => Ok(Type::Bool),
                "u8" | "u16" | "u32" | "u64" | "usize" | "i8" | "i16" | "i32" | "i64" | "f32"
                | "f64" => Ok(Type::Number(if name == "f64" {
                    crate::ir::Number::F64
                } else {
                    crate::ir::Number::from_name(name).unwrap()
                })),
                _ => Err(format!("unsupported Rust primitive '{name}'")),
            };
        }
        if raw["tuple"].as_array().is_some_and(Vec::is_empty) {
            return Ok(Type::Void);
        }
        if raw["generic"] == "Self"
            && let Some(id) = owner
        {
            return Ok(Type::Foreign(id));
        }
        if let Some(slice) = raw.get("slice") {
            let item = self.ty(slice, owner)?;
            if item.number().is_some() || item == Type::Bool {
                return Ok(Type::Slice(item.atom().unwrap()));
            }
        }
        if let Some(path) = raw.get("resolved_path") {
            let id = path["id"].as_u64();
            let canonical = id
                .and_then(|id| self.document["paths"][id.to_string()]["path"].as_array())
                .map(|parts| {
                    parts
                        .iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join("::")
                });
            match canonical.as_deref() {
                Some("alloc::string::String") => return Ok(Type::String),
                Some("core::option::Option" | "core::result::Result") => {
                    let args = &path["args"]["angle_bracketed"]["args"];
                    let item = self
                        .ty(&args[0]["type"], owner)?
                        .atom()
                        .ok_or("unsupported Rust return payload")?;
                    if matches!(item.ty(), Type::Str | Type::Slice(_)) {
                        return Err("unsupported borrowed Rust return payload".into());
                    }
                    return Ok(if canonical.as_deref() == Some("core::option::Option") {
                        Type::Option(item)
                    } else {
                        Type::Result(item, crate::ir::Atom::StdError(StdError::Foreign))
                    });
                }
                _ => {}
            }
            if path["args"].is_null()
                && let Some(id) = id.and_then(|id| self.opaque.get(&id))
            {
                return Ok(Type::Foreign(*id));
            }
        }
        Err(format!("unsupported Rust signature type {}", raw))
    }
}

pub fn audit(metadata: &Value, root: &str) -> Result<Vec<String>, String> {
    let nodes = metadata["resolve"]["nodes"]
        .as_array()
        .ok_or("unsafe inspection needs the resolved Cargo graph")?;
    let packages = metadata["packages"]
        .as_array()
        .ok_or("unsafe inspection needs Cargo package sources")?;
    let mut pending = vec![root];
    let mut seen = HashSet::new();
    let mut inspect_expansions = Vec::new();
    while let Some(id) = pending.pop() {
        if !seen.insert(id) {
            continue;
        }
        let node = nodes
            .iter()
            .find(|node| node["id"] == id)
            .ok_or("unsafe inspection found an incomplete Cargo graph")?;
        pending.extend(
            node["dependencies"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str),
        );
        let package = packages
            .iter()
            .find(|package| package["id"] == id)
            .ok_or("unsafe inspection found missing Cargo package metadata")?;
        for target in package["targets"].as_array().into_iter().flatten() {
            if target["kind"].as_array().is_some_and(|kinds| {
                kinds
                    .iter()
                    .any(|kind| kind == "custom-build" || kind == "proc-macro")
            }) {
                return Err(format!(
                    "--deny-unsafe cannot inspect executable Cargo build scripts or proc macros in {id}"
                ));
            }
        }
        if !package["links"].is_null() {
            return Err(format!(
                "--deny-unsafe cannot inspect linked native code in {id}"
            ));
        }
        if id == root {
            continue;
        }
        let directory = Path::new(
            package["manifest_path"]
                .as_str()
                .ok_or("missing dependency manifest path")?,
        )
        .parent()
        .ok_or("missing dependency source directory")?;
        inspect_directory(directory)?;
        inspect_expansions.push(id.to_owned());
    }
    Ok(inspect_expansions)
}

fn inspect_directory(directory: &Path) -> Result<(), String> {
    for entry in fs::read_dir(directory)
        .map_err(|e| format!("--deny-unsafe cannot inspect {}: {e}", directory.display()))?
    {
        let entry = entry.map_err(|e| e.to_string())?;
        let kind = entry.file_type().map_err(|e| e.to_string())?;
        let path = entry.path();
        if kind.is_symlink() {
            return Err(format!(
                "--deny-unsafe cannot inspect symlink {}",
                path.display()
            ));
        }
        if kind.is_dir() {
            if !matches!(entry.file_name().to_str(), Some("target" | ".git")) {
                inspect_directory(&path)?;
            }
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            let source = fs::read_to_string(&path).map_err(|e| e.to_string())?;
            let tokens = source
                .parse::<proc_macro2::TokenStream>()
                .map_err(|e| format!("--deny-unsafe cannot tokenize {}: {e}", path.display()))?;
            if privileged_tokens(tokens) {
                return Err(format!(
                    "--deny-unsafe rejected unsafe code or unresolved source inclusion in {}",
                    path.display()
                ));
            }
        }
    }
    Ok(())
}

pub fn audit_expansion(id: &str, source: &[u8]) -> Result<(), String> {
    let source = std::str::from_utf8(source).map_err(|error| {
        format!("--deny-unsafe cannot read Rust macro expansions in {id}: {error}")
    })?;
    let tokens = source
        .parse::<proc_macro2::TokenStream>()
        .map_err(|error| {
            format!("--deny-unsafe cannot tokenize Rust macro expansions in {id}: {error}")
        })?;
    if privileged_tokens(tokens) {
        return Err(format!(
            "--deny-unsafe rejected unsafe code in expanded Rust for {id}"
        ));
    }
    Ok(())
}

fn privileged_tokens(tokens: proc_macro2::TokenStream) -> bool {
    use proc_macro2::TokenTree::{Group, Ident};
    let mut tokens = tokens.into_iter().peekable();
    while let Some(token) = tokens.next() {
        let privileged = match token {
            Group(group) => privileged_tokens(group.stream()),
            Ident(ident) if ident == "extern" => {
                !matches!(tokens.peek(), Some(Ident(next)) if next == "crate")
            }
            Ident(ident) => matches!(
                ident.to_string().as_str(),
                "unsafe"
                    | "include"
                    | "global_asm"
                    | "asm"
                    | "link_name"
                    | "link_section"
                    | "no_mangle"
                    | "export_name"
            ),
            _ => false,
        };
        if privileged {
            return true;
        }
    }
    false
}
