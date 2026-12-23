mod elf;
mod minimal;
mod project;
mod scaffold;
mod translation;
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
    let mut loaded = packages::load(options)?;
    if options.analysis == crate::analysis::Level::Ultra
        && (loaded.foreign.native.is_some() || loaded.foreign.project.is_some())
    {
        return Err("-fanalyze-ultra cannot prove foreign dependencies. Isolate foreign calls or use -fanalyze".into());
    }
    if loaded.library && options.check_llvm {
        return Err("--check-llvm requires an executable".into());
    }
    if loaded.library && options.check_binary {
        return Err("--check-binary requires an executable build".into());
    }
    if loaded.library
        && options.mode == Mode::Build
        && options.verification.is_none()
        && options.lean.is_none()
        && options.output.is_some()
    {
        return Err("a library has no executable output; run cdt without -o to validate it".into());
    }
    use crate::verification::{self, Lean};
    let domains = if options.check_level == 3
        || options
            .verification
            .as_ref()
            .is_some_and(|request| request.file.is_none())
    {
        verification::contracts::domains(&loaded.program.functions, loaded.sources.maps())
    } else {
        vec![]
    };
    let names =
        if options.check_level > 1 || options.verification.is_some() || options.lean.is_some() {
            loaded
                .program
                .functions
                .iter()
                .map(|f| f.name.clone())
                .collect::<Vec<_>>()
        } else {
            vec![]
        };
    let info = if options.warnings.active() {
        loaded
            .program
            .functions
            .iter()
            .map(crate::analysis::SourceFunction::from)
            .collect::<Vec<_>>()
    } else {
        vec![]
    };
    let contracts = crate::verification::contracts::prepare(&mut loaded.program, options.contracts)
        .map_err(|error| loaded.sources.render(&[error]))?;
    let mut program = semantics::check(loaded.program, &loaded.foreign, options.contracts)
        .map_err(|error| loaded.sources.render(&[error]))?;
    let (mut errors, mut warnings) = crate::analysis::check(&program, &info, &options.warnings);
    if errors.is_empty() && options.analysis != crate::analysis::Level::Base {
        let (more, notes) = crate::analysis::analyze(
            &program,
            options.analysis,
            &options.warnings,
            options.exact_float,
        );
        errors.extend(more);
        warnings.extend(notes);
    }
    if !warnings.is_empty() {
        eprintln!("{}", loaded.sources.render(&warnings));
    }
    if !errors.is_empty() {
        return Err(loaded.sources.render(&errors));
    }
    let proof_rust = |program: &crate::ir::Program| {
        rust::emit(
            program,
            false,
            options.runtime,
            loaded.sources.maps(),
            &loaded.foreign,
            true,
        )
    };
    let lean = if options.lean == Some(Lean::Generator) {
        let schedule = verification::schedules::Schedule::build(&program);
        let baseline = verification::lean::generator::capture(&program, names.len());
        crate::optimize::run(&mut program, options.optimization);
        let candidate = rust::emit(
            &program,
            false,
            options.runtime,
            loaded.sources.maps(),
            &loaded.foreign,
            false,
        );
        Some(verification::lean::generator::export(
            schedule,
            &baseline,
            &program,
            &candidate.source,
        )?)
    } else if options.lean == Some(Lean::Aeneas) {
        Some(verification::aeneas::extract(
            &proof_rust(&program),
            &names,
            &contracts,
        )?)
    } else if options.lean == Some(Lean::Direct) {
        Some(
            verification::lean::export(&program, &names, &contracts)
                .map_err(|error| loaded.sources.render(&[error]))?,
        )
    } else {
        None
    };
    if let Some(lean) = lean {
        use std::{fs::OpenOptions, io::Write};
        let path = options
            .output
            .clone()
            .unwrap_or_else(|| options.input.with_extension("lean"));
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&path)
            .map_err(|error| format!("cannot create Lean export '{}': {error}", path.display()))?;
        return file
            .write_all(lean.as_bytes())
            .map_err(|error| error.to_string());
    }
    let baseline = options
        .verification
        .as_ref()
        .and_then(|v| v.opt.as_ref())
        .map(|name| {
            verification::optimizer::baseline(
                &program,
                &names,
                &contracts,
                name,
                proof_rust(&program),
            )
        })
        .transpose()?;
    let validation = if options.check_level > 1 {
        if loaded.foreign.native.is_some() || loaded.foreign.project.is_some() {
            return Err("translation replay excludes foreign dependencies".into());
        }
        let mut plan = verification::translation::plan(&program, &names, &contracts);
        match verification::schedules::Schedule::build(&program) {
            Ok(schedule) => plan.schedule = Some(schedule),
            Err(reason) if options.replay_threads || options.require_coverage => {
                return Err(format!("entry schedule not covered: {reason}"));
            }
            Err(reason) => eprintln!("cdt: entry schedule omitted: {reason}"),
        }
        if options.check_level == 3 {
            let automatic = verification::automatic::generate(
                &program,
                &contracts,
                &Default::default(),
                &names,
            )?;
            plan.proofs.push_str(&automatic.source);
            plan.harnesses.extend(automatic.harnesses);
            plan.text_inputs = automatic.text_inputs;
        }
        Some(plan)
    } else {
        None
    };
    crate::optimize::run(&mut program, options.optimization);
    if let Some(schedule) = validation.as_ref().and_then(|v| v.schedule.as_ref()) {
        schedule.validate(&program)?;
    }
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
        options.verification.is_some(),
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
    if let Some(plan) = validation {
        translation::validate(options, &loaded.foreign, &rust, plan, &domains, || {
            proof_rust(&program)
        })?;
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
    if let Some(request) = &options.verification {
        let harness = if let Some(baseline) = baseline {
            baseline.finish(&program, &rust)?
        } else if request.file.is_none() {
            crate::verification::automatic::generate(&program, &contracts, request, &names)?
        } else {
            Default::default()
        };
        crate::verification::kani::harness(workspace.path(), request, &harness.source)?;
        return crate::verification::kani::run(
            workspace.path(),
            options,
            &rust.source_map,
            &domains,
            harness.text_inputs,
        );
    }
    project::run_cargo(loaded.library, workspace.path(), options, &rust.source_map)?;
    if options.check_binary {
        elf::check(&project::executable(workspace.path(), options))?;
    }
    if let Some(lock) = loaded.lock {
        lock.write()?;
    }

    if !loaded.library && options.mode == Mode::Build {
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
