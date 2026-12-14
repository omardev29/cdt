use std::{
    collections::hash_map::DefaultHasher,
    fs,
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    process::Command,
};

use crate::driver::scratch::Scratch;

pub fn checkout(workspace: &Path, origin: &str, revision: &str) -> Result<PathBuf, String> {
    validate_revision(revision)?;
    validate_origin(origin)?;
    let mut hash = DefaultHasher::new();
    origin.hash(&mut hash);
    let store = workspace
        .join(".cdt/git")
        .join(format!("{:016x}", hash.finish()));
    fs::create_dir_all(&store).map_err(|error| format!("cannot create Git cache: {error}"))?;
    let cache = store.join(revision.to_ascii_lowercase());
    if !cache.is_dir() {
        let scratch = Scratch::new(&store)
            .map_err(|error| format!("cannot stage Git dependency: {error}"))?;
        let source = scratch.path();
        git(source, &["init", "--quiet"])?;
        git(
            source,
            &[
                "fetch",
                "--quiet",
                "--depth=1",
                "--no-tags",
                "--",
                origin,
                revision,
            ],
        )?;
        git(source, &["checkout", "--quiet", "--detach", revision])?;
        if let Err(error) = fs::rename(source, &cache)
            && !cache.is_dir()
        {
            return Err(format!("cannot publish Git dependency: {error}"));
        }
    }
    let head = git(&cache, &["rev-parse", "HEAD"])?;
    if !head.trim().eq_ignore_ascii_case(revision) {
        return Err(format!(
            "cached Git dependency does not match revision {revision}"
        ));
    }
    let dirty = git(
        &cache,
        &[
            "status",
            "--porcelain",
            "--untracked-files=all",
            "--ignored",
        ],
    )?;
    if !dirty.trim().is_empty() {
        return Err(format!(
            "cached Git dependency {revision} has local modifications"
        ));
    }
    Ok(cache)
}

pub(super) fn default_revision(directory: &Path, origin: &str) -> Result<String, String> {
    validate_origin(origin)?;
    let listing = git(
        directory,
        &["ls-remote", "--exit-code", "--", origin, "HEAD"],
    )?;
    let revision = listing
        .split_whitespace()
        .next()
        .ok_or("Git origin has no default commit")?;
    validate_revision(revision)?;
    Ok(revision.to_ascii_lowercase())
}

pub(super) fn validate_revision(revision: &str) -> Result<(), String> {
    if revision.len() != 40 || !revision.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Err("Git dependencies require a full 40-digit commit revision".into())
    } else {
        Ok(())
    }
}

fn validate_origin(origin: &str) -> Result<(), String> {
    if origin.is_empty() || origin.starts_with('-') || origin.contains("::") {
        Err("invalid or unsupported Git origin".into())
    } else {
        Ok(())
    }
}

fn git(directory: &Path, arguments: &[&str]) -> Result<String, String> {
    let result = Command::new("git")
        .current_dir(directory)
        .env("GIT_TERMINAL_PROMPT", "0")
        .args([
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "protocol.ext.allow=never",
            "-c",
            "protocol.file.allow=always",
        ])
        .args(arguments)
        .output()
        .map_err(|error| format!("cannot run Git: {error}"))?;
    if !result.status.success() {
        return Err(format!(
            "Git {} failed: {}",
            arguments[0],
            String::from_utf8_lossy(&result.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&result.stdout).into_owned())
}
