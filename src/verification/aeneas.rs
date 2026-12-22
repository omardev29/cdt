//! Optional Rust -> Charon LLBC -> Aeneas extraction. No source-level fallback.
use super::contracts::Contract;
use crate::{backend::rust::Emission, driver::scratch::Scratch};
use std::{collections::HashMap, env, fs, process::Command};

const AENEAS: &str = "nightly-2026.12.22-6aaefc2";
const CHARON: &str = "bea3fcc27f625ee05ffe2a1acd1d761e8d2f32b9";

fn run(command: &mut Command, tool: &str) -> Result<String, String> {
    let output = command.output().map_err(|error| {
        format!("cannot start {tool}: {error}. Install the optional Aeneas {AENEAS} bundle")
    })?;
    let log = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    if !output.status.success() {
        return Err(format!(
            "{tool} extraction failed: {}",
            log.lines().take(15).collect::<Vec<_>>().join("\n")
        ));
    }
    Ok(log)
}

pub fn extract(
    rust: &Emission,
    names: &[String],
    contracts: &HashMap<usize, Contract>,
) -> Result<String, String> {
    if !rust.std_modules.is_empty() || !rust.native_calls.is_empty() {
        return Err(
            "Aeneas export needs a standalone Rust translation without external dependencies"
                .into(),
        );
    }
    let roots: Vec<_> = names
        .iter()
        .enumerate()
        .filter(|(id, _)| contracts.is_empty() || contracts.contains_key(id))
        .collect();
    if roots.is_empty() {
        return Err("Aeneas export needs at least one free function".into());
    }
    let work = Scratch::new(&env::temp_dir()).map_err(|e| e.to_string())?;
    let dir = work.path();
    let command = |tool: &str| {
        let mut cmd = Command::new(tool);
        cmd.current_dir(dir);
        cmd
    };
    if !run(command("charon").arg("version"), "Charon")?.contains(CHARON)
        || !run(command("aeneas").arg("-version"), "Aeneas")?.contains(AENEAS)
    {
        return Err(format!(
            "use the paired Charon and Aeneas binaries from {AENEAS}"
        ));
    }
    fs::write(dir.join("model.rs"), &rust.source).map_err(|e| e.to_string())?;
    let mut charon = command("charon");
    charon.args(["rustc", "--preset", "aeneas", "--sysroot", "default"]);
    let mut header = format!("-- cdt Rust extraction via Aeneas {AENEAS}, Charon {CHARON}\n");
    for (id, name) in &roots {
        charon.arg("--start-from").arg(format!("crate::fn_{id}"));
        header.push_str(&format!("-- fn_{id} = {name}\n"));
    }
    run(
        charon.args([
            "--",
            "--edition=2024",
            "--crate-type=lib",
            "-Awarnings",
            "model.rs",
        ]),
        "Charon",
    )?;
    run(
        command("aeneas").args([
            "-backend",
            "lean",
            "-no-progress-bar",
            "-abort-on-error",
            "-dest",
            "out",
            "model.llbc",
        ]),
        "Aeneas",
    )?;
    let model = fs::read_to_string(dir.join("out/Model.lean"))
        .map_err(|e| format!("missing Aeneas model: {e}"))?;
    if model
        .split_whitespace()
        .any(|token| matches!(token, "sorry" | "admit" | "axiom"))
        || roots.iter().any(|(id, _)| {
            !model
                .lines()
                .any(|line| line.starts_with(&format!("def fn_{id} ")))
        })
    {
        return Err("incomplete Aeneas extraction, expected concrete definitions for all selected functions".into());
    }
    Ok(header + &model)
}
