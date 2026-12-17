mod minimal;
mod project;
mod scaffold;
pub use scaffold::create;
pub(crate) mod scratch;

use std::{
    env, fs,
    path::{Path, PathBuf},
};

use crate::{
    backend::rust,
    cli::{Mode, Options},
    packages, semantics,
};

use scratch::Scratch;

pub fn compile(options: &Options) -> Result<(), String> {
    let loaded = packages::load(options)?;
    if loaded.library && options.mode == Mode::Build {
        return Err(
            "a library has no executable entry; use cdt --check or import it from an application"
                .into(),
        );
    }
    let mut program = semantics::check(loaded.program, &loaded.foreign)
        .map_err(|error| loaded.sources.render(&[error]))?;
    crate::optimize::run(&mut program, options.optimization);
    if loaded.foreign.native.is_some() {
        eprintln!(
            "warning: this build uses generated unsafe C ABI wrappers; foreign code must honor its declared contracts"
        );
    }
    let rust = rust::emit(
        &program,
        options.verbose,
        options.runtime,
        loaded.sources.maps(),
        &loaded.foreign,
    );

    if options.runtime.minimal()
        && let Some(module) = rust.std_modules.iter().find(|module| {
            !matches!(
                **module,
                "console" | "range" | "collections" | "random" | "libm"
            )
        })
    {
        return Err(format!(
            "--runtime={} supports the prelude only and this program requires {module}",
            options.runtime.name()
        ));
    }
    if options.mode == Mode::Emit {
        let path = options
            .output
            .clone()
            .unwrap_or_else(|| options.input.with_extension("rust"));
        fs::create_dir(&path).map_err(|error| {
            format!(
                "cannot create Rust output directory '{}': {error}",
                path.display()
            )
        })?;
        project::write(
            &path,
            &rust,
            options.optimization,
            options.runtime,
            &loaded.foreign,
        )
        .map_err(|e| format!("cannot write Rust project '{}': {e}", path.display()))?;
        return loaded.lock.map_or(Ok(()), |lock| lock.write());
    }

    let workspace = Scratch::new(&env::temp_dir())
        .map_err(|e| format!("cannot create build directory: {e}"))?;
    project::write(
        workspace.path(),
        &rust,
        options.optimization,
        options.runtime,
        &loaded.foreign,
    )
    .map_err(|e| format!("cannot write temporary Rust project: {e}"))?;
    project::run_cargo(workspace.path(), options, &rust.source_map)?;
    if let Some(lock) = loaded.lock {
        lock.write()?;
    }

    if options.mode == Mode::Build {
        let output = options
            .output
            .clone()
            .unwrap_or_else(|| default_output(&options.input));
        publish(
            &project::executable(workspace.path(), options),
            &output,
            &options.input,
        )
        .map_err(|error| format!("cannot write executable '{}': {error}", output.display()))?;
    }
    Ok(())
}

fn default_output(input: &Path) -> PathBuf {
    if input.extension().is_some() {
        input.with_extension("")
    } else {
        input.with_extension("out")
    }
}

fn publish(executable: &Path, output: &Path, source: &Path) -> std::io::Result<()> {
    if let Ok(existing) = output.canonicalize()
        && existing == source.canonicalize()?
    {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "output would overwrite the source",
        ));
    }
    let parent = output
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let stage = Scratch::new(parent)?;
    let staged_file = stage.path().join("executable");
    fs::copy(executable, &staged_file)?;
    fs::rename(staged_file, output)
}
