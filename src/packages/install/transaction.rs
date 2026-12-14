use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub(super) struct Transaction<'a> {
    stage: &'a Path,
    files: Vec<(PathBuf, Option<PathBuf>)>,
    directories: Vec<PathBuf>,
    committed: bool,
}

impl<'a> Transaction<'a> {
    pub fn new(stage: &'a Path) -> Self {
        Self {
            stage,
            files: Vec::new(),
            directories: Vec::new(),
            committed: false,
        }
    }

    pub fn directory(&mut self, path: &Path) -> Result<(), String> {
        match fs::create_dir(path) {
            Ok(()) => self.directories.push(path.to_owned()),
            Err(error)
                if error.kind() == io::ErrorKind::AlreadyExists
                    && fs::symlink_metadata(path).is_ok_and(|entry| entry.is_dir()) => {}
            Err(error) => return Err(format!("cannot prepare '{}': {error}", path.display())),
        }
        Ok(())
    }

    pub fn replace(
        &mut self,
        staged: &Path,
        destination: &Path,
        replace: bool,
    ) -> Result<(), String> {
        let backup = match fs::symlink_metadata(destination) {
            Ok(metadata) if replace && !metadata.is_symlink() => {
                let backup = self.stage.join(format!("old-{}", self.files.len()));
                fs::rename(destination, &backup).map_err(|error| {
                    format!("cannot stage old '{}': {error}", destination.display())
                })?;
                Some(backup)
            }
            Ok(_) => {
                return Err(format!(
                    "destination '{}' is already in use",
                    destination.display()
                ));
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => {
                return Err(format!(
                    "cannot inspect '{}': {error}",
                    destination.display()
                ));
            }
        };
        self.files.push((destination.to_owned(), backup));
        fs::rename(staged, destination)
            .map_err(|error| format!("cannot publish '{}': {error}", destination.display()))
    }

    pub fn commit(mut self) {
        self.committed = true;
    }
}

impl Drop for Transaction<'_> {
    fn drop(&mut self) {
        if self.committed {
            return;
        }
        for (destination, backup) in self.files.iter().rev() {
            if destination.exists() {
                let discard = self.stage.join("rolled-back").with_extension(
                    self.files
                        .iter()
                        .position(|(name, _)| name == destination)
                        .unwrap()
                        .to_string(),
                );
                let _ = fs::rename(destination, discard);
            }
            if let Some(backup) = backup {
                let _ = fs::rename(backup, destination);
            }
        }
        for directory in self.directories.iter().rev() {
            let _ = fs::remove_dir(directory);
        }
    }
}
