mod project;
mod scratch;

use std::{
    env, fs,
    path::{Path, PathBuf},
};

use crate::{
    backend::rust,
    cli::{Mode, Options},
    config, semantics, syntax,
};

use scratch::Scratch;

pub fn compile(options: &Options) -> Result<(), String> {
    let source = fs::read_to_string(&options.input)
        .map_err(|error| format!("{}: error: {error}", options.input.display()))?;
    let flags = config::flags(options)?;
    let program = syntax::parse(&source, options.script, &flags)
        .and_then(|program| semantics::check(program).map_err(|error| vec![error]))
        .map_err(|errors| {
            errors
                .iter()
                .map(|error| error.render(&options.input, &source))
                .collect::<Vec<_>>()
                .join("\n")
        })?;
    let rust = rust::emit(&program, options.verbose);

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
        return project::write(&path, &rust, options.optimization)
            .map_err(|error| format!("cannot write Rust project '{}': {error}", path.display()));
    }

    let workspace = Scratch::new(&env::temp_dir())
        .map_err(|e| format!("cannot create build directory: {e}"))?;
    project::write(workspace.path(), &rust, options.optimization)
        .map_err(|e| format!("cannot write temporary Rust project: {e}"))?;
    project::run_cargo(workspace.path(), options, &rust.source_map)?;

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
