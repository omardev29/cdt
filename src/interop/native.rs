use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::{OsStr, OsString},
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use crate::{
    ir::{Atom, Number, StdError, Type, UseMode},
    packages::{confined, read_manifest},
};

use super::{Catalog, Signature};

#[derive(Default)]
pub struct NativeProject {
    libraries: BTreeMap<String, Library>,
    bindings: BTreeMap<String, Binding>,
}

struct Binding {
    library: String,
    rust: String,
    c: String,
}

struct Library {
    headers: Vec<String>,
    includes: Vec<PathBuf>,
    sources: Vec<PathBuf>,
    links: Vec<String>,
    library_dirs: Vec<PathBuf>,
    defines: Vec<String>,
    contracts: BTreeMap<String, String>,
}

impl NativeProject {
    pub fn register(
        &mut self,
        root: &Path,
        alias: &str,
    ) -> Result<Vec<(String, Result<Signature, String>)>, String> {
        let library = Library::read(root, alias)?;
        let scratch = crate::driver::scratch::Scratch::new(&std::env::temp_dir())
            .map_err(|error| error.to_string())?;
        let source = scratch.path().join("headers.c");
        let declarations = scratch.path().join("declarations");
        let headers = library
            .headers
            .iter()
            .map(|header| format!("#include {header}\n"))
            .collect::<String>();
        fs::write(&source, headers).map_err(|error| error.to_string())?;
        let mut compiler = tool("CC", "gcc");
        compiler
            .current_dir(root)
            .args(["-std=c17", "-fsyntax-only", "-aux-info"])
            .arg(&declarations);
        for path in &library.includes {
            compiler.arg("-I").arg(path);
        }
        for define in &library.defines {
            compiler.arg("-D").arg(define);
        }
        compiler.arg(&source);
        successful(&mut compiler, "discovering C declarations with GCC")?;
        let declarations = fs::read_to_string(declarations).map_err(|error| error.to_string())?;
        let mut symbols = BTreeMap::new();
        for row in declarations.lines() {
            if let Some((name, result)) = self.binding(alias, row, &library.contracts) {
                if alias != "libc" || name == "strlen" {
                    symbols.insert(name, result);
                }
            }
        }
        self.libraries.insert(alias.to_owned(), library);
        Ok(symbols.into_iter().collect())
    }

    fn binding(
        &mut self,
        alias: &str,
        row: &str,
        contracts: &BTreeMap<String, String>,
    ) -> Option<(String, Result<Signature, String>)> {
        let declaration = row.split_once("*/ extern ")?.1;
        let (prefix, arguments) = declaration.split_once(" (")?;
        let (c_return, name) = prefix.trim_end().rsplit_once(' ')?;
        if !identifier(name) {
            return None;
        }
        let parse = || -> Result<_, String> {
            let result = scalar(c_return).ok_or("unsupported C return ABI")?;
            let args = arguments
                .strip_suffix(");")
                .ok_or("expected a complete C prototype")?;
            if args.is_empty() || row.contains(":OC */") {
                return Err("unprototyped C functions require an adapter".into());
            }
            if args.contains("...") || args.contains('(') {
                return Err("callbacks and variadic C calls require a C-ABI adapter".into());
            }
            let parts: Vec<_> = if args == "void" {
                Vec::new()
            } else {
                args.split(',').map(str::trim).collect()
            };
            let binding = format!("cdt_c_{}_{alias}_{name}", alias.len());
            let contract = contracts.get(name).map(String::as_str);
            let mut types = Vec::new();
            let mut wrapper_args = Vec::new();
            let mut abi_args = Vec::new();
            let mut call_args = Vec::new();
            let mut map_error = false;
            match (contract, parts.as_slice()) {
                (Some("utf8_cstr"), [part]) if *part == "const char *" => {
                    types.push((Type::Str, UseMode::Read));
                    wrapper_args.push("text: &str".into());
                    abi_args.push("text: *const core::ffi::c_char".into());
                    call_args.push("text.as_ptr()".into());
                    map_error = true;
                }
                (Some("bytes_for_call"), [pointer, count])
                    if matches!(*pointer, "const uint8_t *" | "const unsigned char *")
                        && *count == "size_t" =>
                {
                    types.push((Type::Slice(Atom::Number(Number::U8)), UseMode::Read));
                    wrapper_args.push("bytes: &[u8]".into());
                    abi_args.push("bytes: *const u8".into());
                    abi_args.push("count: usize".into());
                    call_args.push("bytes.as_ptr()".into());
                    call_args.push("bytes.len()".into());
                }
                (Some(_), _) => {
                    return Err("the C prototype does not match the declared contract".into());
                }
                (None, _) => {
                    for (index, part) in parts.iter().enumerate() {
                        let ty = scalar(part).filter(|ty| *ty != Type::Void)
                            .ok_or("C pointers, aggregates and custom types require an explicit contract or adapter")?;
                        types.push((ty, UseMode::Read));
                        abi_args.push(format!("a{index}: {}", rust_type(ty)));
                        wrapper_args.push(abi_args.last().unwrap().clone());
                        call_args.push(format!("a{index}"));
                    }
                }
            }
            let rust = rust_type(result);
            let wrapped = if map_error {
                format!("Result<{rust}, super::CdtForeignError>")
            } else {
                rust
            };
            let call = format!("unsafe {{ raw({}) }}", call_args.join(", "));
            let body = if map_error {
                format!(
                    r#"let text = std::ffi::CString::new(text).map_err(|_| super::CdtForeignError("C string contains an embedded NUL"))?; Ok({call})"#
                )
            } else {
                call
            };
            let c_args = parts
                .iter()
                .enumerate()
                .map(|(index, ty)| format!("{ty} arg{index}"))
                .collect::<Vec<_>>();
            let c_arguments = (0..parts.len())
                .map(|index| format!("arg{index}"))
                .collect::<Vec<_>>();
            let abi = format!("{binding}_abi");
            let return_c = if result == Type::Void { "" } else { "return " };
            let c = format!(
                "{c_return} {abi}({}) {{ {return_c}{name}({}); }}\n",
                if c_args.is_empty() {
                    "void".into()
                } else {
                    c_args.join(", ")
                },
                c_arguments.join(", ")
            );
            let wrapper = format!(
                "pub fn {binding}({}) -> {wrapped} {{\n    unsafe extern \"C\" {{ #[link_name = {abi:?}] fn raw({}) -> {}; }}\n    {body}\n}}\n",
                wrapper_args.join(", "),
                abi_args.join(", "),
                rust_type(result),
            );
            let signature = Signature {
                rust_path: format!("crate::cdt_native::{binding}"),
                parameters: types,
                result: if map_error {
                    Type::Result(
                        result
                            .atom()
                            .ok_or("the string contract requires a non-void result")?,
                        Atom::StdError(StdError::Foreign),
                    )
                } else {
                    result
                },
                map_error: false,
                receiver: false,
            };
            Ok((
                binding,
                Binding {
                    library: alias.into(),
                    rust: wrapper,
                    c,
                },
                signature,
            ))
        };
        let mapped = parse()
            .map(|(binding, source, signature)| {
                self.bindings.insert(binding, source);
                signature
            })
            .map_err(|message: String| format!("C symbol '{alias}.{name}': {message}"));
        Some((name.to_owned(), mapped))
    }

    pub fn write(&self, root: &Path, calls: &BTreeSet<String>) -> Result<(), String> {
        let bindings: Vec<_> = calls.iter().map(|call| &self.bindings[call]).collect();
        let code = bindings
            .iter()
            .map(|binding| binding.rust.as_str())
            .collect::<String>();
        fs::write(root.join("src/native.rs"), code).map_err(|error| error.to_string())?;
        if bindings.is_empty() {
            return Ok(());
        }
        let mut build = String::from(
            "fn main() {\n  use std::{env, path::PathBuf, process::Command};\n  let out = PathBuf::from(env::var_os(\"OUT_DIR\").unwrap());\n",
        );
        for (alias, library) in &self.libraries {
            let forwards: String = bindings
                .iter()
                .filter(|binding| &binding.library == alias)
                .map(|binding| binding.c.as_str())
                .collect();
            if forwards.is_empty() {
                continue;
            }
            let bridge = format!("cdt_c_{alias}.c");
            let headers = library
                .headers
                .iter()
                .map(|header| format!("#include {header}\n"))
                .collect::<String>();
            fs::write(root.join(&bridge), headers + &forwards)
                .map_err(|error| error.to_string())?;
            let bridge = PathBuf::from(bridge);
            let mut objects = Vec::new();
            let mut cpp = false;
            for (index, source) in std::iter::once(&bridge).chain(&library.sources).enumerate() {
                let object = format!("{alias}_{index}.o");
                let is_cpp = matches!(
                    source.extension().and_then(OsStr::to_str),
                    Some("cc" | "cpp" | "cxx" | "C")
                );
                cpp |= is_cpp;
                let (variable, fallback) = if is_cpp { ("CXX", "c++") } else { ("CC", "cc") };
                build.push_str(&format!("  let mut compiler = Command::new(env::var_os({variable:?}).unwrap_or_else(|| {fallback:?}.into()));\n"));
                if is_cpp {
                    build.push_str("  compiler.arg(\"-std=c++17\");\n");
                }
                build.push_str("  compiler.args([\"-O2\", \"-fPIC\", \"-c\"]);\n");
                for include in &library.includes {
                    build.push_str(&format!(
                        "  compiler.arg(\"-I\").arg({:?});\n",
                        include.to_string_lossy()
                    ));
                }
                for define in &library.defines {
                    build.push_str(&format!("  compiler.arg(\"-D\").arg({define:?});\n"));
                }
                build.push_str(&format!("  assert!(compiler.arg({:?}).arg(\"-o\").arg(out.join({object:?})).status().unwrap().success());\n", source.to_string_lossy()));
                objects.push(object);
            }
            if !objects.is_empty() {
                let archive = format!("libcdt_c_{alias}.a");
                build.push_str(&format!("  let mut archive = Command::new(env::var_os(\"AR\").unwrap_or_else(|| \"ar\".into()));\n  archive.arg(\"crs\").arg(out.join({archive:?}));\n"));
                for object in objects {
                    build.push_str(&format!("  archive.arg(out.join({object:?}));\n"));
                }
                build.push_str("  assert!(archive.status().unwrap().success());\n  println!(\"cargo::rustc-link-search=native={}\", out.display());\n");
                build.push_str(&format!(
                    "  println!(\"cargo::rustc-link-lib=static=cdt_c_{alias}\");\n"
                ));
            }
            if cpp {
                build.push_str("  println!(\"cargo::rustc-link-lib=stdc++\");\n");
            }
            for path in &library.library_dirs {
                build.push_str(&format!(
                    "  println!(\"cargo::rustc-link-search=native={{}}\", {:?});\n",
                    path.to_string_lossy()
                ));
            }
            for link in &library.links {
                build.push_str(&format!("  println!(\"cargo::rustc-link-lib={link}\");\n"));
            }
        }
        build.push_str("}\n");
        fs::write(root.join("build.rs"), build).map_err(|error| error.to_string())
    }
}

impl Library {
    fn read(root: &Path, alias: &str) -> Result<Self, String> {
        let manifest = root.join("cdt.toml");
        let table = if manifest.is_file() {
            read_manifest(&manifest)?
        } else {
            toml::Table::new()
        };
        let section = table
            .get("dependencies")
            .and_then(|deps| deps.get("c"))
            .and_then(|c| c.get(alias))
            .and_then(toml::Value::as_table);
        if section.is_none() && alias == "libc" {
            return Ok(Self {
                headers: vec!["<string.h>".into()],
                includes: Vec::new(),
                sources: Vec::new(),
                links: Vec::new(),
                library_dirs: Vec::new(),
                defines: Vec::new(),
                contracts: BTreeMap::from([("strlen".into(), "utf8_cstr".into())]),
            });
        }
        let section = section
            .ok_or_else(|| format!("declare [dependencies.c.{alias}] with headers in cdt.toml"))?;
        let strings = |name| -> Result<Vec<String>, String> {
            let Some(items) = section.get(name) else {
                return Ok(Vec::new());
            };
            items
                .as_array()
                .ok_or_else(|| format!("C {name} must be a string array"))?
                .iter()
                .map(|item| {
                    item.as_str()
                        .map(str::to_owned)
                        .ok_or_else(|| format!("C {name} must be a string array"))
                })
                .collect()
        };
        let paths = |name| -> Result<Vec<PathBuf>, String> {
            strings(name)?
                .into_iter()
                .map(|path| confined(root, &path))
                .collect()
        };
        let mut headers = Vec::new();
        for header in strings("headers")? {
            if let Ok(path) = confined(root, &header) {
                if path.to_string_lossy().contains(['"', '\n', '\r']) {
                    return Err("invalid C header path".into());
                }
                headers.push(format!("\"{}\"", path.display()));
            } else if header
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"_./-".contains(&byte))
                && !header.is_empty()
                && !header.starts_with('/')
                && !header.split('/').any(|part| part == "..")
            {
                headers.push(format!("<{header}>"));
            } else {
                return Err(format!("invalid C header '{header}'"));
            }
        }
        if headers.is_empty() {
            return Err("C dependency must declare at least one header".into());
        }
        let mut contracts = BTreeMap::new();
        if let Some(values) = section.get("contracts") {
            for (name, value) in values.as_table().ok_or("C contracts must be a table")? {
                contracts.insert(
                    name.clone(),
                    value
                        .as_str()
                        .ok_or("C contract value must be text")?
                        .into(),
                );
            }
        }
        let links = strings("link")?;
        let defines = strings("defines")?;
        if links.iter().any(|name| {
            !name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"+_-".contains(&byte))
        }) {
            return Err("invalid C link name".into());
        }
        Ok(Self {
            headers,
            includes: paths("include_dirs")?,
            sources: paths("sources")?,
            links,
            library_dirs: paths("library_dirs")?,
            defines,
            contracts,
        })
    }
}

fn identifier(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
}

fn scalar(name: &str) -> Option<Type> {
    use Number::*;
    Some(Type::Number(match name.trim() {
        "void" => return Some(Type::Void),
        "_Bool" | "bool" => return Some(Type::Bool),
        "int8_t" | "signed char" => I8,
        "uint8_t" | "unsigned char" => U8,
        "int16_t" | "short" | "short int" => I16,
        "uint16_t" | "unsigned short" | "short unsigned int" => U16,
        "int32_t" | "int" | "signed int" => I32,
        "uint32_t" | "unsigned int" => U32,
        "int64_t" | "long" | "long int" | "long long int" => I64,
        "uint64_t" | "unsigned long" | "long unsigned int" | "long long unsigned int" => U64,
        "size_t" => Usize,
        "float" => F32,
        "double" => F64,
        _ => return None,
    }))
}
fn rust_type(ty: Type) -> String {
    match ty {
        Type::Void => "()".into(),
        Type::Bool => "bool".into(),
        Type::Number(number) => number.rust().into(),
        _ => unreachable!("checked C scalar"),
    }
}

fn tool(variable: &str, default: &str) -> Command {
    Command::new(std::env::var_os(variable).unwrap_or_else(|| OsString::from(default)))
}
fn successful(command: &mut Command, operation: &str) -> Result<(), String> {
    let output = command
        .output()
        .map_err(|error| format!("{operation}: {error}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "{operation} failed:\n{}",
            String::from_utf8_lossy(&output.stderr)
        ))
    }
}

impl Catalog {
    pub fn import_c(
        &mut self,
        root: &Path,
        parts: &[String],
    ) -> Result<Vec<(String, String)>, String> {
        let Some((alias, path)) = parts.split_first() else {
            return Err("a C import needs a library alias".into());
        };
        if !identifier(alias) {
            return Err("invalid C library alias".into());
        }
        let key = format!("c.{alias}");
        if !self.inspected.contains_key(&key) {
            let functions = self
                .native
                .get_or_insert_with(NativeProject::default)
                .register(root, alias)?;
            let mut names = Vec::new();
            for (name, signature) in functions {
                self.symbols
                    .insert(format!("#foreign.c.{alias}.{name}"), signature);
                names.push(name);
            }
            self.inspected.insert(key.clone(), names);
        }
        let requested = path.join(".");
        let items = self.inspected[&key]
            .iter()
            .filter_map(|name| {
                let suffix = if requested.is_empty() {
                    name.as_str()
                } else if *name == requested {
                    ""
                } else {
                    return None;
                };
                Some((suffix.to_owned(), format!("#foreign.c.{alias}.{name}")))
            })
            .collect::<Vec<_>>();
        if items.is_empty() {
            Err(format!(
                "C library '{alias}' has no declared function '{requested}'"
            ))
        } else {
            Ok(items)
        }
    }
}
