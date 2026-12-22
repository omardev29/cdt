//! Package and module resolution for the C∆ frontend.
mod git;
mod install;
pub(crate) mod link;
mod lock;
mod manifest;
pub(crate) use manifest::{confined, read as read_manifest};

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};

use crate::{
    cli::Options,
    diagnostics::{self, Diagnostic},
    syntax::{self, ast},
};

pub use install::install;
pub use manifest::default_entry;

pub fn project_root(directory: &Path) -> PathBuf {
    manifest::find(directory)
        .and_then(|path| path.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| directory.to_owned())
}

pub struct Loaded {
    pub foreign: crate::interop::Catalog,
    pub program: ast::Program,
    pub sources: Sources,
    pub lock: Option<lock::Update>,
    pub library: bool,
}

#[derive(Default)]
pub struct Sources {
    files: Vec<(usize, PathBuf, String)>,
    offset: usize,
}

impl Sources {
    fn parse(
        &mut self,
        display: PathBuf,
        path: &Path,
        flags: &std::collections::BTreeMap<String, bool>,
        script: bool,
        module: bool,
    ) -> Result<ast::Program, String> {
        let source = fs::read_to_string(path)
            .map_err(|error| format!("{}: error: {error}", display.display()))?;
        let offset = self.offset;
        self.offset += source.lines().count().max(1) + 1;
        let result = syntax::parse(&source, script, module, offset, flags);
        self.files.push((offset, display, source));
        result.map_err(|errors| self.render(&errors))
    }

    pub fn render(&self, errors: &[Diagnostic]) -> String {
        diagnostics::render_with(errors, |position| {
            self.files
                .iter()
                .rev()
                .find(|(offset, _, _)| *offset < position.line)
                .map(|(offset, path, source)| (*offset, path.as_path(), source.as_str()))
                .unwrap()
        })
    }

    pub fn maps(&self) -> impl Iterator<Item = (usize, PathBuf, &str)> + '_ {
        self.files
            .iter()
            .map(|(offset, path, source)| (*offset, path.clone(), source.as_str()))
    }
}

struct Module {
    package: usize,
    program: ast::Program,
    imports: Vec<ResolvedImport>,
}

struct ResolvedImport {
    target: ImportTarget,
    member: Option<String>,
}

enum ImportTarget {
    Source { package: usize, module: usize },
    Standard,
    Foreign(Vec<(String, String)>),
}

struct Resolver<'a> {
    foreign: crate::interop::Catalog,
    workspace: PathBuf,
    options: &'a Options,
    manifest_override: Option<&'a toml::Table>,
    staged_vendor: Option<&'a Path>,
    library: bool,
    packages: Vec<manifest::Manifest>,
    active_packages: Vec<PathBuf>,
    identities: HashMap<String, usize>,
    modules: Vec<Module>,
    module_ids: HashMap<PathBuf, usize>,
    sources: Sources,
}

pub fn load(options: &Options) -> Result<Loaded, String> {
    let entry = options
        .input
        .canonicalize()
        .map_err(|error| format!("{}: error: {error}", options.input.display()))?;
    let directory = entry.parent().unwrap();
    let manifest = manifest::find(directory);
    let root = manifest
        .as_ref()
        .map_or(directory, |path| path.parent().unwrap())
        .to_path_buf();
    let library = if let Some(path) = manifest.as_ref().filter(|_| !options.script) {
        let table = manifest::read(path)?;
        manifest::is_library(&table)?
            && manifest::entry(&root, &table).is_ok_and(|path| path == entry)
    } else {
        false
    };
    let mut resolver = Resolver {
        foreign: Default::default(),
        workspace: root.clone(),
        options,
        manifest_override: None,
        staged_vendor: None,
        library,
        packages: Vec::new(),
        active_packages: Vec::new(),
        identities: HashMap::new(),
        modules: Vec::new(),
        module_ids: HashMap::new(),
        sources: Sources::default(),
    };
    resolver.package(root.clone(), true, None)?;
    let lock = if manifest.is_some() {
        lock::validate(&root, &resolver.packages, options)?
    } else if options.locked {
        return Err("--locked requires a package manifest and cdt.lock".into());
    } else {
        None
    };
    resolver.module(0, entry, true)?;
    if options.deny_unsafe && !options.runtime.minimal() {
        let target = options
            .target
            .clone()
            .unwrap_or_else(crate::cli::native_linux_target);
        resolver.foreign.audit_rust(&root, &target)?;
    }
    let program =
        link::combine(resolver.modules).map_err(|error| resolver.sources.render(&[error]))?;
    Ok(Loaded {
        foreign: resolver.foreign,
        program,
        sources: resolver.sources,
        lock,
        library,
    })
}

impl Resolver<'_> {
    fn package(
        &mut self,
        root: PathBuf,
        entry: bool,
        identity: Option<String>,
    ) -> Result<usize, String> {
        let existing_identity = identity
            .as_ref()
            .and_then(|id| self.identities.get(id))
            .copied();
        let physical = existing_identity.map_or(&root, |index| &self.packages[index].root);
        if let Some(start) = self
            .active_packages
            .iter()
            .position(|path| path == physical)
        {
            let chain = self.active_packages[start..]
                .iter()
                .chain(std::iter::once(&root))
                .map(|path| path.display().to_string())
                .collect::<Vec<_>>()
                .join(" -> ");
            return Err(format!("package dependency cycle: {chain}"));
        }
        if let Some(index) = self
            .packages
            .iter()
            .position(|package| package.root == root)
        {
            return Ok(index);
        }
        if let Some(index) = existing_identity {
            return Ok(index);
        }
        let path = root.join("cdt.toml");
        let table = if entry && let Some(table) = self.manifest_override {
            table.clone()
        } else if path.is_file() {
            manifest::read(&path)?
        } else {
            toml::Table::new()
        };
        let package = manifest::load(
            root.clone(),
            &table,
            self.options,
            entry,
            &self.workspace,
            self.staged_vendor,
        )?;
        let dependencies = package
            .dependencies
            .iter()
            .map(|dep| (dep.root.clone(), dep.identity.clone()))
            .collect::<Vec<_>>();
        let index = self.packages.len();
        self.packages.push(package);
        if let Some(identity) = identity {
            self.identities.insert(identity, index);
        }
        self.active_packages.push(root);
        for (edge, (dependency, identity)) in dependencies.into_iter().enumerate() {
            let target = self.package(dependency, false, identity)?;
            self.packages[index].dependencies[edge].root = self.packages[target].root.clone();
        }
        self.active_packages.pop();
        Ok(index)
    }

    fn module(&mut self, package: usize, path: PathBuf, entry: bool) -> Result<usize, String> {
        if let Some(&id) = self.module_ids.get(&path) {
            return Ok(id);
        }
        let id = self.modules.len();
        self.module_ids.insert(path.clone(), id);
        let display = if entry {
            self.options.input.clone()
        } else {
            path.clone()
        };
        let program = self.sources.parse(
            display,
            &path,
            &self.packages[package].flags,
            entry && self.options.script,
            !entry || self.library,
        )?;
        let requested: Vec<_> = program
            .imports
            .iter()
            .map(|import| (import.path.parts.clone(), import.path.position))
            .collect();
        self.modules.push(Module {
            package,
            program,
            imports: Vec::new(),
        });
        let mut imports = Vec::new();
        for (parts, position) in requested {
            if matches!(parts[0].as_str(), "rust" | "c") {
                let message = if self.options.runtime.minimal() {
                    Err(format!(
                        "--runtime={} supports the prelude only and cannot import foreign libraries ({})",
                        self.options.runtime.name(),
                        parts[0]
                    ))
                } else if parts[0] == "c" {
                    if self.options.deny_unsafe {
                        Err("--deny-unsafe rejects C imports because their ABI boundary requires unsafe Rust".into())
                    } else if self
                        .options
                        .target
                        .as_deref()
                        .is_some_and(|target| target != crate::cli::native_linux_target())
                        || !cfg!(all(target_os = "linux", target_arch = "x86_64"))
                    {
                        Err(
                            "automatic C bindings currently require native Linux x86-64 and GCC"
                                .into(),
                        )
                    } else {
                        self.foreign.import_c(&self.workspace, &parts[1..])
                    }
                } else {
                    let target = self
                        .options
                        .target
                        .clone()
                        .unwrap_or_else(crate::cli::native_linux_target);
                    self.foreign.import_rust(
                        &self.workspace,
                        &parts[1..],
                        &target,
                        self.options.deny_unsafe,
                    )
                };
                let names = message.map_err(|message| {
                    self.sources.render(&[Diagnostic::new(position, message)])
                })?;
                imports.push(ResolvedImport {
                    target: ImportTarget::Foreign(names),
                    member: None,
                });
                continue;
            }
            if parts[0] == "std" {
                if self.options.runtime.minimal() {
                    let diagnostic = Diagnostic::new(
                        position,
                        format!(
                            "--runtime={} supports the prelude only and cannot import '{}'",
                            self.options.runtime.name(),
                            parts.join(".")
                        ),
                    );
                    return Err(self.sources.render(&[diagnostic]));
                }
                imports.push(ResolvedImport {
                    target: ImportTarget::Standard,
                    member: None,
                });
                continue;
            }
            let (origin, path, member) = self
                .resolve_path(package, &parts)
                .map_err(|message| self.sources.render(&[Diagnostic::new(position, message)]))?;
            let module = self.module(origin, path, false)?;
            imports.push(ResolvedImport {
                target: ImportTarget::Source {
                    package: origin,
                    module,
                },
                member,
            });
        }
        self.modules[id].imports = imports;
        Ok(id)
    }

    fn resolve_path(
        &self,
        package: usize,
        parts: &[String],
    ) -> Result<(usize, PathBuf, Option<String>), String> {
        let parent = &self.packages[package];
        let (origin, path) =
            if let Some(dep) = parent.dependencies.iter().find(|dep| dep.alias == parts[0]) {
                (
                    self.packages
                        .iter()
                        .position(|package| package.root == dep.root)
                        .unwrap(),
                    &parts[1..],
                )
            } else {
                (package, parts)
            };
        let root = &self.packages[origin].source;
        if let Some(module) = find_module(root, path)? {
            return Ok((origin, module, None));
        }
        if let Some((member, module)) = path.split_last()
            && let Some(path) = find_module(root, module)?
        {
            return Ok((origin, path, Some(member.clone())));
        }
        Err(format!("cannot resolve import '{}'", parts.join(".")))
    }
}

fn find_module(root: &Path, parts: &[String]) -> Result<Option<PathBuf>, String> {
    let name = parts.join("/");
    let candidates = if name.is_empty() {
        ["lib.cdt".into(), "mod.cdt".into()]
    } else {
        [format!("{name}.cdt"), format!("{name}/mod.cdt")]
    };
    for relative in candidates {
        if root.join(&relative).is_file() {
            return manifest::confined(root, &relative).map(Some);
        }
    }
    Ok(None)
}

fn validate_install(
    root: &Path,
    application: &toml::Table,
    staged_vendor: Option<&Path>,
    alias: &str,
    lockfile: &mut toml::Table,
) -> Result<(), String> {
    for release in [false, true] {
        let options = Options::inspection(root.join("cdt.toml"), release);
        let mut resolver = Resolver {
            foreign: Default::default(),
            workspace: root.to_owned(),
            options: &options,
            manifest_override: Some(application),
            staged_vendor,
            library: false,
            packages: Vec::new(),
            active_packages: Vec::new(),
            identities: HashMap::new(),
            modules: Vec::new(),
            module_ids: HashMap::new(),
            sources: Sources::default(),
        };
        resolver.package(root.to_owned(), true, None)?;
        if let Some(dependency) = resolver.packages[0]
            .dependencies
            .iter()
            .find(|dep| dep.alias == alias)
        {
            let index = resolver
                .packages
                .iter()
                .position(|package| package.root == dependency.root)
                .ok_or("dependency was not resolved")?;
            let input = manifest::library_entry(&resolver.packages[index])?;
            resolver.module(index, input, false)?;
            let program = link::combine(std::mem::take(&mut resolver.modules))
                .map_err(|error| resolver.sources.render(&[error]))?;
            let typed = crate::semantics::check(program, &resolver.foreign, false)
                .map_err(|error| resolver.sources.render(&[error]))?;
            let (errors, _) = crate::analysis::check(&typed, &[], &Default::default());
            if !errors.is_empty() {
                return Err(resolver.sources.render(&errors));
            }
        }
        lock::record(lockfile, &resolver.packages, &options)?;
    }
    Ok(())
}
