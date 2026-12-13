//! Package and module resolution for the C∆ frontend.
mod git;
mod link;
mod lock;
mod manifest;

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

pub use manifest::default_entry;

pub struct Loaded {
    pub program: ast::Program,
    pub sources: Sources,
    pub lock: Option<lock::Update>,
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

    pub fn maps(&self) -> impl Iterator<Item = (usize, PathBuf)> + '_ {
        self.files
            .iter()
            .map(|(offset, path, _)| (*offset, path.clone()))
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
}

struct Resolver<'a> {
    workspace: PathBuf,
    options: &'a Options,
    packages: Vec<manifest::Manifest>,
    active_packages: Vec<PathBuf>,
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
    let mut resolver = Resolver {
        workspace: root.clone(),
        options,
        packages: Vec::new(),
        active_packages: Vec::new(),
        modules: Vec::new(),
        module_ids: HashMap::new(),
        sources: Sources::default(),
    };
    resolver.package(root.clone(), true)?;
    let lock = if manifest.is_some() {
        lock::validate(&root, &resolver.packages, options)?
    } else if options.locked {
        return Err("--locked requires a package manifest and cdt.lock".into());
    } else {
        None
    };
    resolver.module(0, entry, true)?;
    let program =
        link::combine(resolver.modules).map_err(|error| resolver.sources.render(&[error]))?;
    Ok(Loaded {
        program,
        sources: resolver.sources,
        lock,
    })
}

impl Resolver<'_> {
    fn package(&mut self, root: PathBuf, entry: bool) -> Result<usize, String> {
        if let Some(start) = self.active_packages.iter().position(|path| *path == root) {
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
        let path = root.join("cdt.toml");
        let table = if path.is_file() {
            manifest::read(&path)?
        } else {
            toml::Table::new()
        };
        let package = manifest::load(root.clone(), &table, self.options, entry, &self.workspace)?;
        let dependencies = package
            .dependencies
            .iter()
            .map(|dep| dep.root.clone())
            .collect::<Vec<_>>();
        let index = self.packages.len();
        self.packages.push(package);
        self.active_packages.push(root);
        for dependency in dependencies {
            self.package(dependency, false)?;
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
            !entry,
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
            if parts[0] == "std" {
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
