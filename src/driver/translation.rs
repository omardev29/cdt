use super::*;
use crate::{
    interop::Catalog,
    verification::{kani, translation::Plan},
};
use std::{io::Write, process::Command};

pub(super) fn validate(
    options: &Options,
    foreign: &Catalog,
    rust: &rust::Emission,
    plan: Plan,
    domains: &[serde_json::Value],
    proof: impl FnOnce() -> rust::Emission,
) -> Result<(), String> {
    eprintln!(
        "cdt: translation coverage: {} selected, {} omitted (function roots)",
        plan.checked.len(),
        plan.skipped.len()
    );
    if !plan.skipped.is_empty() {
        if options.require_coverage {
            return Err(format!(
                "incomplete translation coverage: {}",
                plan.skipped.join(", ")
            ));
        }
        eprintln!(
            "cdt: outside automatic scalar translation checks: {}",
            plan.skipped.join(", ")
        );
    }
    if plan.checked.is_empty() && (!options.replay_threads || options.check_level == 3) {
        return Err("no eligible scalar function for translation checks; use --check-level=1 or isolate a pure int/bool function".into());
    }
    let work = Scratch::new(&env::temp_dir()).map_err(|e| e.to_string())?;
    let root = work.path();
    project::write(root, rust, options.optimization, options.runtime, foreign)
        .map_err(|e| e.to_string())?;
    // Only the disposable project turns the fatal exit into a private
    // panic payload. Ordinary panics and recoverable errors cannot match it.
    let instrumented = rust.source.replace(
        "\nfn cdt_fatal(message: &str) -> ! {",
        "\nfn cdt_fatal(message: &str) -> ! { std::panic::panic_any(CdtFatal);",
    );
    fs::write(
        root.join("src/main.rs"),
        format!("{instrumented}\nstruct CdtFatal;\n"),
    )
    .map_err(|e| e.to_string())?;
    let replay = if options.replay_threads {
        plan.schedule
            .as_ref()
            .ok_or("missing worker model")?
            .replay(root)?
    } else {
        String::new()
    };
    let mut entry = fs::OpenOptions::new()
        .append(true)
        .open(root.join("src/main.rs"))
        .map_err(|e| e.to_string())?;
    writeln!(
        entry,
        "\n#[cfg(test)] mod cdt_translation {{ {replay} {} }}",
        plan.tests
    )
    .map_err(|e| e.to_string())?;
    drop(entry);
    let output = Command::new(env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .current_dir(root)
        .env_remove("CARGO_BUILD_TARGET")
        .args([
            "test",
            "--frozen",
            "--quiet",
            "--target-dir",
            "target",
            "--",
            "cdt_translation::",
        ])
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success()
        || !String::from_utf8_lossy(&output.stdout).contains(&format!(
            "ok. {} passed;",
            plan.checked.len() + usize::from(options.replay_threads)
        ))
    {
        return Err(format!(
            "IR to Rust translation replay failed\n{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    if options.replay_threads {
        eprintln!("cdt: 16 generated Rust thread traces accepted");
    }
    if !plan.checked.is_empty() {
        eprintln!(
            "cdt: sampled IR to Rust translation for {}",
            plan.checked.join(", ")
        );
    }
    if options.check_level == 3 {
        let proof = proof();
        let other = Scratch::new(&env::temp_dir()).map_err(|e| e.to_string())?;
        let root = other.path();
        project::write(root, &proof, options.optimization, options.runtime, foreign)
            .map_err(|e| e.to_string())?;
        let request = kani::Request::default();
        kani::harness(root, &request, &plan.proofs)?;
        kani::execute(
            root,
            options,
            &proof.source_map,
            domains,
            plan.text_inputs,
            &request,
            &plan.harnesses,
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{cli::Runtime, syntax, verification::translation};
    #[test]
    fn rejects_corrupt_emission_before_publication() {
        let text = "func id(x: int) -> int:\n\treturn x\nfunc main() -> void:\n\treturn\n";
        let ast = syntax::parse(text, false, false, 0, &Default::default()).unwrap();
        let catalog = Catalog::default();
        let ir = semantics::check(ast, &catalog, false).unwrap();
        let plan = translation::plan(&ir, &["id".into()], &Default::default());
        let mut candidate = rust::emit(
            &ir,
            false,
            Runtime::Hosted,
            [(0, "id.cdt".into(), text)],
            &catalog,
            false,
        );
        assert!(candidate.source.contains("return Ok(v_x_0);"));
        candidate.source = candidate
            .source
            .replace("return Ok(v_x_0);", "return Ok(0_i64);");
        let mut options = Options::inspection("id.cdt".into(), false);
        options.check_level = 2;
        let err =
            validate(&options, &catalog, &candidate, plan, &[], || unreachable!()).unwrap_err();
        assert!(err.contains("translation mismatch in fn_0"), "{err}");
    }
}

#[cfg(test)]
mod faults {
    use super::*;
    use crate::{cli::Runtime, syntax, verification::translation};
    #[test]
    fn fatal_rejection_and_recoverable_data_are_distinct() {
        let text = "func guarded(x: int) -> int:\n\treturn 10 / x\nfunc checked(x: int) -> Result[int, int]:\n\treturn Err(x)\nfunc main() -> void:\n\treturn\n";
        let ast = syntax::parse(text, false, false, 0, &Default::default()).unwrap();
        let catalog = Catalog::default();
        let ir = semantics::check(ast, &catalog, false).unwrap();
        let plan = translation::plan(
            &ir,
            &["guarded".into(), "checked".into()],
            &Default::default(),
        );
        let mut candidate = rust::emit(
            &ir,
            false,
            Runtime::Hosted,
            [(0, "guard.cdt".into(), text)],
            &catalog,
            false,
        );
        let source = &candidate.source;
        let line = source
            .lines()
            .find(|line| line.contains("checked_div"))
            .unwrap();
        let mutation = source.replace(
            line,
            &format!("    if v_x_0 == 0 {{ return Ok(0); }}\n{line}"),
        );
        let err_line = source
            .lines()
            .find(|line| line.contains("return Ok(Err("))
            .unwrap();
        candidate.source = mutation.replace(err_line, "    cdt_fatal(\"lost recoverable error\");");
        let mut options = Options::inspection("guard.cdt".into(), false);
        options.check_level = 2;
        let err =
            validate(&options, &catalog, &candidate, plan, &[], || unreachable!()).unwrap_err();
        assert!(
            err.contains("missing checked rejection in fn_0")
                && err.contains("unexpected translation error in fn_1"),
            "{err}"
        );
    }
}
