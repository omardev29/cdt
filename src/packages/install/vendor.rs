use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    io::{self, Read},
    path::Path,
};

use super::{git, manifest};

pub(super) fn stage(
    workspace: &Path,
    stage: &Path,
    alias: &str,
    checkout: &Path,
    source: &str,
    revision: &str,
) -> Result<toml::Table, String> {
    fs::create_dir_all(stage.join(".cdt")).map_err(|error| error.to_string())?;
    let mut graph = Graph {
        workspace,
        stage,
        active: HashSet::new(),
        locations: HashMap::new(),
        digests: BTreeMap::new(),
    };
    graph.copy(
        Node {
            root: checkout,
            repo: checkout,
            origin: source,
            revision,
        },
        alias.to_owned(),
    )?;
    Ok(toml::Table::from_iter(
        graph
            .digests
            .into_iter()
            .map(|(key, value)| (key, value.into())),
    ))
}

pub(super) fn verify(workspace: &Path, record: &toml::Table) -> Result<(), String> {
    let trees = manifest::section(record, "trees")?.ok_or("missing vendored paths in cdt.lock")?;
    for (name, value) in trees {
        if !valid_location(name) {
            return Err("invalid vendored path in cdt.lock".into());
        }
        let expected = value
            .as_str()
            .ok_or("invalid vendored digest in cdt.lock")?;
        let path = workspace.join("vendor").join(name);
        if digest(&path)? != expected {
            return Err(format!(
                "vendored dependency '{}' has local changes",
                path.display()
            ));
        }
    }
    Ok(())
}

struct Node<'a> {
    root: &'a Path,
    repo: &'a Path,
    origin: &'a str,
    revision: &'a str,
}

impl Node<'_> {
    fn identity(&self) -> String {
        let path = self.root.strip_prefix(self.repo).unwrap();
        format!("{}@{}:{}", self.origin, self.revision, path.display())
    }
}

struct Graph<'a> {
    workspace: &'a Path,
    stage: &'a Path,
    active: HashSet<String>,
    locations: HashMap<String, String>,
    digests: BTreeMap<String, String>,
}

impl Graph<'_> {
    fn copy(&mut self, node: Node<'_>, location: String) -> Result<String, String> {
        let identity = node.identity();
        if self.active.contains(&identity) {
            return Err(format!("package dependency cycle involving {identity}"));
        }
        if let Some(location) = self.locations.get(&identity) {
            return Ok(location.clone());
        }
        if self
            .locations
            .values()
            .any(|previous| *previous == location)
        {
            return Err("vendored package identities conflict".into());
        }
        self.active.insert(identity.clone());
        let target = self.stage.join(&location);
        copy_tree(node.root, &target)
            .map_err(|error| format!("cannot copy {}: {error}", node.root.display()))?;
        let mut metadata = manifest::read(&target.join("cdt.toml"))?;
        let portable = toml::Table::from_iter([
            ("git".to_owned(), node.origin.into()),
            ("rev".to_owned(), node.revision.into()),
            (
                "subpath".to_owned(),
                node.root
                    .strip_prefix(node.repo)
                    .unwrap()
                    .to_str()
                    .ok_or("package path must be UTF-8")?
                    .into(),
            ),
        ]);
        metadata.insert("cdt-vendored".to_owned(), portable.into());
        if let Some(dependencies) = metadata
            .get_mut("dependencies")
            .and_then(toml::Value::as_table_mut)
            && let Some(entries) = dependencies
                .get_mut("cdelta")
                .and_then(toml::Value::as_table_mut)
        {
            for (alias, value) in entries {
                let spec = value
                    .as_table_mut()
                    .ok_or_else(|| format!("dependency '{alias}' must be a table"))?;
                let local = manifest::optional_string(spec, "path")?;
                let remote = manifest::optional_string(spec, "git")?;
                let rev = manifest::optional_string(spec, "rev")?;
                let checkout;
                let resolved;
                let dependency = match (local, remote, rev) {
                    (Some(path), None, None) if !Path::new(path).is_absolute() => {
                        resolved = node
                            .root
                            .join(path)
                            .canonicalize()
                            .map_err(|error| format!("cannot resolve '{alias}': {error}"))?;
                        if !resolved.starts_with(node.repo) {
                            return Err(format!(
                                "local dependency '{alias}' escapes its Git checkout"
                            ));
                        }
                        Node {
                            root: &resolved,
                            ..node
                        }
                    }
                    (None, Some(source), Some(revision)) => {
                        if source.starts_with("./") || source.starts_with("../") {
                            return Err(format!(
                                "relative Git origin for '{alias}' is not portable; use a Git URL"
                            ));
                        }
                        checkout = git::checkout(self.workspace, source, revision)?;
                        Node {
                            root: &checkout,
                            repo: &checkout,
                            origin: source,
                            revision,
                        }
                    }
                    _ => {
                        return Err(format!(
                            "dependency '{alias}' requires a portable path or pinned Git origin"
                        ));
                    }
                };
                let target_location =
                    format!(".cdt/{}", fingerprint(dependency.identity().as_bytes()));
                let child = self.copy(dependency, target_location)?;
                let leaf = child
                    .strip_prefix(".cdt/")
                    .ok_or("vendored dependency points into the active package")?;
                let relative = if location.starts_with(".cdt/") {
                    format!("../{leaf}")
                } else {
                    format!("../.cdt/{leaf}")
                };
                spec.remove("git");
                spec.remove("rev");
                spec.insert("path".to_owned(), relative.into());
            }
        }
        fs::write(target.join("cdt.toml"), metadata.to_string())
            .map_err(|error| error.to_string())?;
        self.active.remove(&identity);
        self.locations.insert(identity, location.clone());
        self.digests.insert(location.clone(), digest(&target)?);
        Ok(location)
    }
}

fn valid_location(name: &str) -> bool {
    name.strip_prefix(".cdt/").map_or_else(
        || crate::config::valid_name(name),
        |leaf| leaf.len() == 16 && leaf.bytes().all(|byte| byte.is_ascii_hexdigit()),
    )
}

fn copy_tree(source: &Path, target: &Path) -> io::Result<()> {
    fs::create_dir(target)?;
    for item in fs::read_dir(source)? {
        let item = item?;
        if item.file_name() == ".git" {
            continue;
        }
        let next = target.join(item.file_name());
        let kind = item.file_type()?;
        if kind.is_dir() {
            copy_tree(&item.path(), &next)?;
        } else if kind.is_file() {
            fs::copy(item.path(), next)?;
        } else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "vendoring requires regular files and directories: {}",
                    item.path().display()
                ),
            ));
        }
    }
    Ok(())
}

struct Fingerprint(u64);

impl Fingerprint {
    fn new() -> Self {
        Self(0xcbf29ce484222325)
    }

    fn bytes(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 = (self.0 ^ u64::from(*byte)).wrapping_mul(0x100000001b3);
        }
    }

    fn text(&self) -> String {
        format!("{:016x}", self.0)
    }
}

fn fingerprint(bytes: &[u8]) -> String {
    let mut hash = Fingerprint::new();
    hash.bytes(bytes);
    hash.text()
}

pub(super) fn digest(path: &Path) -> Result<String, String> {
    let mut hash = Fingerprint::new();
    hash_tree(path, &mut hash)
        .map_err(|error| format!("cannot inspect '{}': {error}", path.display()))?;
    Ok(hash.text())
}

fn hash_tree(path: &Path, hash: &mut Fingerprint) -> io::Result<()> {
    if !fs::symlink_metadata(path)?.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected a vendored directory",
        ));
    }
    let mut entries = fs::read_dir(path)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        let name = entry.file_name();
        let kind = entry.file_type()?;
        let bytes = name.as_encoded_bytes();
        hash.bytes(&(bytes.len() as u64).to_le_bytes());
        hash.bytes(bytes);
        if kind.is_dir() {
            hash.bytes(b"D");
            hash_tree(&entry.path(), hash)?;
            hash.bytes(b"E");
        } else if kind.is_file() {
            hash.bytes(b"F");
            hash.bytes(&entry.metadata()?.len().to_le_bytes());
            let mut input = fs::File::open(entry.path())?;
            let mut buffer = [0; 8192];
            loop {
                let n = input.read(&mut buffer)?;
                if n == 0 {
                    break;
                }
                hash.bytes(&buffer[..n]);
            }
        } else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "unexpected link in vendored package",
            ));
        }
    }
    Ok(())
}
