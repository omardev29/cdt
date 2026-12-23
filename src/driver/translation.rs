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
    proof: impl FnOnce() -> rust::Emission,
) -> Result<(), String> {
    if !plan.skipped.is_empty() {
        eprintln!(
            "cdt: outside automatic scalar translation checks: {}",
            plan.skipped.join(", ")
        );
    }
    if plan.checked.is_empty() {
        return Err("no eligible scalar function for translation checks; use --check-level=1 or isolate a pure int/bool function".into());
    }
    let work = Scratch::new(&env::temp_dir()).map_err(|e| e.to_string())?;
    let root = work.path();
    project::write(root, rust, options.optimization, options.runtime, foreign)
        .map_err(|e| e.to_string())?;
    let mut entry = fs::OpenOptions::new()
        .append(true)
        .open(root.join("src/main.rs"))
        .map_err(|e| e.to_string())?;
    writeln!(
        entry,
        "\n#[cfg(test)] mod cdt_translation {{ {} }}",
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
        || !String::from_utf8_lossy(&output.stdout)
            .contains(&format!("ok. {} passed;", plan.checked.len()))
    {
        return Err(format!(
            "IR to Rust translation replay failed\n{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    eprintln!(
        "cdt: sampled IR to Rust translation for {}",
        plan.checked.join(", ")
    );
    if options.check_level == 3 {
        let proof = proof();
        let other = Scratch::new(&env::temp_dir()).map_err(|e| e.to_string())?;
        let root = other.path();
        project::write(root, &proof, options.optimization, options.runtime, foreign)
            .map_err(|e| e.to_string())?;
        let request = kani::Request {
            file: None,
            harness: None,
            unwind: None,
            ir: None,
            opt: None,
        };
        let expected = plan
            .proofs
            .lines()
            .filter_map(|s| {
                s.strip_prefix("#[kani::proof] fn ")?
                    .split_once('(')
                    .map(|p| p.0.to_owned())
            })
            .collect::<Vec<_>>();
        if expected.len() != plan.checked.len() {
            return Err("incomplete translation harness set".into());
        }
        kani::harness(root, &request, &plan.proofs)?;
        kani::execute(
            root,
            options,
            &proof.source_map,
            &[],
            false,
            &request,
            &expected,
        )?;
    }
    Ok(())
}
