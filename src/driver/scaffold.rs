use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

use crate::{cli::Create, config::valid_name};

use super::scratch::Scratch;

pub fn create(command: &Create) -> Result<(), String> {
    let path = env::current_dir()
        .map_err(|error| error.to_string())?
        .join(&command.path);
    let path = if path.exists() {
        path.canonicalize().map_err(|error| error.to_string())?
    } else {
        path
    };
    let default_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("project")
        .replace('-', "_");
    let name = command.name.as_deref().unwrap_or(&default_name);
    if !valid_name(name) || matches!(name, "std" | "rust" | "c") {
        return Err("project name must be a C∆ identifier; choose one with --name".into());
    }
    let kind = if command.library {
        "library"
    } else {
        "application"
    };
    let entry = if command.library {
        "lib.cdt"
    } else {
        "main.cdt"
    };
    let source = if command.library {
        "export func double(value: int) -> int:\n\treturn value * 2\n"
    } else {
        "func main() -> void:\n\tprintln(\"Hello from C∆\")\n"
    };
    let mut created = Created::default();
    created
        .directory(&path)
        .map_err(|error| format!("cannot create '{}': {error}", path.display()))?;
    if path.join("cdt.toml").symlink_metadata().is_ok() {
        return Err(format!("'{}' already contains cdt.toml", path.display()));
    }
    created
        .directory(&path.join("src"))
        .map_err(|error| format!("cannot create src: {error}"))?;
    let staging = Scratch::new(&path).map_err(|error| format!("cannot stage project: {error}"))?;
    let manifest = format!(
        "[package]\nname = \"{name}\"\nkind = \"{kind}\"\nstandard = 2027\nsource = \"src\"\nentry = \"src/{entry}\"\n"
    );
    for (relative, contents) in [
        ("cdt.toml".to_owned(), manifest),
        (format!("src/{entry}"), source.to_owned()),
    ] {
        let staged = staging.path().join(relative.rsplit('/').next().unwrap());
        fs::write(&staged, contents).map_err(|error| error.to_string())?;
        let destination = path.join(relative);
        fs::hard_link(&staged, &destination)
            .map_err(|error| format!("cannot create '{}': {error}", destination.display()))?;
        created.files.push(destination);
    }
    created.committed = true;
    println!("Created C∆ {kind} {name} in {}", path.display());
    Ok(())
}

#[derive(Default)]
struct Created {
    files: Vec<PathBuf>,
    directories: Vec<PathBuf>,
    committed: bool,
}

impl Created {
    fn directory(&mut self, path: &Path) -> io::Result<()> {
        match fs::create_dir(path) {
            Ok(()) => self.directories.push(path.to_owned()),
            Err(error)
                if error.kind() == io::ErrorKind::AlreadyExists
                    && fs::symlink_metadata(path).is_ok_and(|entry| entry.is_dir()) => {}
            Err(error) => return Err(error),
        }
        Ok(())
    }
}

impl Drop for Created {
    fn drop(&mut self) {
        if self.committed {
            return;
        }
        for file in self.files.iter().rev() {
            let _ = fs::remove_file(file);
        }
        for directory in self.directories.iter().rev() {
            let _ = fs::remove_dir(directory);
        }
    }
}
