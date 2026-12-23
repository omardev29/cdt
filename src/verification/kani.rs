use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

use serde_json::{Value, json};

use crate::{backend::rust::SourceMap, cli::Options};

#[derive(Default)]
pub struct Request {
    pub file: Option<PathBuf>,
    pub harness: Option<String>,
    pub unwind: Option<u32>,
    pub ir: Option<String>,
    pub opt: Option<String>,
}

pub fn run(
    root: &Path,
    options: &Options,
    source_map: &SourceMap,
    domains: &[Value],
    text_inputs: bool,
) -> Result<(), String> {
    let request = options.verification.as_ref().unwrap();
    execute(
        root,
        options,
        source_map,
        domains,
        text_inputs,
        request,
        &[],
    )
}
pub fn execute(
    root: &Path,
    options: &Options,
    source_map: &SourceMap,
    domains: &[Value],
    text_inputs: bool,
    request: &Request,
    expected: &[String],
) -> Result<(), String> {
    // UTF-8 validation grows steeply with the unwinding depth. Preserve
    // Kani unwinding assertions, so an insufficient bound stays inconclusive.
    let unwind = request.unwind.unwrap_or(if text_inputs { 5 } else { 10 });
    let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let command = || {
        let mut command = Command::new(&cargo);
        command
            .current_dir(root)
            .arg("kani")
            .env_remove("CARGO_BUILD_TARGET")
            .env("CARGO_NET_OFFLINE", "true");
        command
    };
    let version = command()
        .arg("--version")
        .output()
        .ok()
        .filter(|result| result.status.success())
        .map(|result| String::from_utf8_lossy(&result.stdout).trim().to_owned());
    let target = options
        .target
        .clone()
        .unwrap_or_else(crate::cli::native_linux_target);
    let mut report = json!({
        "engine": "kani",
        "ir_equivalence":request.ir,
        "automatic_input_bounds": (request.file.is_none() && request.opt.is_none() && request.ir.is_none()).then(||json!({"array_elements":super::automatic::MAX_LEN,"utf8_bytes":super::automatic::MAX_LEN})),
        "version": version,
        "edition": options.edition.unwrap_or(2027),
        "target": target,
        "profile": "hosted-verification",
        "optimization": options.optimization,
        "optimizer_validation":request.opt.as_ref().map(|name| json!({"function":name,"baseline":"0","candidate":options.optimization,"scope":"cdt IR transformations before rustc"})),
        "default_unwind": unwind,
        "harness_filter": request.harness,
        "harness_file": request.file,
        "assumptions": [
            "Discarded console writes evaluate their arguments but omit formatting and OS output",
            "Symbolic class inputs range over stored fields without running constructors",
            "Symbolic inputs are restricted by the selected harness assumptions",
            "A declared Kani harness unwind annotation can override the default",
            "Dependencies are subject to Kani's execution model, including sequential treatment of concurrency"
        ],
    });
    let outcome = if version
        .as_deref()
        .is_some_and(|version| version.contains("Kani Rust Verifier 0.68.0 "))
    {
        let mut run = command();
        run.args([
            "--output-format",
            "terse",
            "-Z",
            "concrete-playback",
            "--concrete-playback",
            "print",
            "-Z",
            "unstable-options",
            "--export-json",
            "kani-results.json",
        ]);
        if let Some(name) = &request.harness {
            run.args(["--harness", name, "--unwind", &unwind.to_string()]);
        } else {
            run.args(["--default-unwind", &unwind.to_string()]);
        }
        let output = run.output().map_err(|error| error.to_string())?;
        let detail = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let engine_report = fs::read(root.join("kani-results.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
        if let Some(engine) = engine_report {
            let (mut outcome, evidence) = classify(
                &engine,
                request,
                source_map,
                &options.input,
                output.status.success(),
            );
            if !expected.is_empty() {
                report["translation_harnesses"] = json!(expected);
                if outcome == "verified"
                    && expected.iter().any(|name| {
                        !evidence.iter().any(|e| {
                            e["name"]
                                .as_str()
                                .is_some_and(|s| s.rsplit("::").next() == Some(name))
                        })
                    })
                {
                    outcome = "inconclusive";
                }
            }
            let scoped: Vec<_> = domains
                .iter()
                .filter(|domain| {
                    evidence.iter().any(|harness| {
                        harness["name"]
                            .as_str()
                            .and_then(|name| name.rsplit("::").next())
                            == domain["harness"].as_str()
                    })
                })
                .collect();
            report["contract_domains"] = json!(scoped);
            report["harnesses"] = evidence.into();
            report["model_warnings"] = detail
                .lines()
                .filter(|line| line.starts_with("warning:") && !line.contains("unstable feature"))
                .collect::<Vec<_>>()
                .into();
            if let Some((_, playback)) = detail.split_once("Concrete playback") {
                report["playback"] = format!(
                    "Concrete playback{}",
                    playback.lines().take(100).collect::<Vec<_>>().join("\n")
                )
                .into();
            }
            outcome
        } else {
            report["diagnostic"] = source_map.remap(detail.trim_end(), &options.input).into();
            "inconclusive"
        }
    } else {
        report["diagnostic"] = "install the supported Kani 0.68.0 and run cargo kani setup".into();
        "inconclusive"
    };
    report["outcome"] = outcome.into();
    println!("{report}");
    if outcome == "verified" {
        Ok(())
    } else {
        Err(format!("Kani verification {outcome}"))
    }
}

fn classify(
    engine: &Value,
    request: &Request,
    source_map: &SourceMap,
    input: &Path,
    success: bool,
) -> (&'static str, Vec<Value>) {
    let Some(results) = engine["verification_results"]["results"].as_array() else {
        return ("inconclusive", Vec::new());
    };
    let mut has_counterexample = false;
    let mut complete = success && !results.is_empty();
    let mut harnesses = Vec::new();
    for result in results {
        let mut properties = Vec::new();
        let mut limitations = Vec::new();
        let mut checked = 0;
        for check in result["checks"].as_array().into_iter().flatten() {
            checked += 1;
            let status = check["status"].as_str().unwrap_or_default();
            let category = check["category"]
                .as_str()
                .unwrap_or_default()
                .to_ascii_lowercase();
            let description = check["description"].as_str().unwrap_or_default();
            let lower = description.to_ascii_lowercase();
            let bound = category.contains("unwind")
                || lower.contains("unwind")
                || lower.contains("unsupported");
            if status == "Failure" && !bound {
                has_counterexample = true;
            }
            if (status == "Failure" && bound)
                || matches!(
                    status,
                    "Undetermined" | "Error" | "Unsatisfiable" | "Uncovered"
                )
                || (category == "cover" && status != "Satisfied")
            {
                complete = false;
                limitations.push(property(check, request, source_map, input));
            } else if status == "Failure" || status == "Satisfied" {
                properties.push(property(check, request, source_map, input));
            }
        }
        complete &= result["status"] == "Success" && checked > 0;
        harnesses.push(json!({
            "name": result["harness_id"],
            "status": result["status"],
            "checks": checked,
            "properties": properties,
            "limitations": limitations,
        }));
    }
    let outcome = if has_counterexample {
        "counterexample"
    } else if complete {
        "verified"
    } else {
        "inconclusive"
    };
    (outcome, harnesses)
}

fn property(check: &Value, request: &Request, source_map: &SourceMap, input: &Path) -> Value {
    let location = &check["location"];
    let file = location["file"].as_str().unwrap_or_default();
    let line = location["line"].as_str().and_then(|line| line.parse().ok());
    let mut location = location.clone();
    if file == "src/main.rs"
        && let Some((file, line, column)) = line.and_then(|line| source_map.locate(line, input))
    {
        location = json!({ "file": file, "line": line, "column": column, "language": "C∆" });
    } else if file == "src/cdt_proofs.rs"
        && let Some(path) = &request.file
    {
        location["file"] = path.to_string_lossy().as_ref().into();
    }
    json!({
        "status": check["status"],
        "category": check["category"],
        "description": check["description"],
        "location": location,
    })
}

pub fn harness(root: &Path, request: &Request, generated: &str) -> Result<(), String> {
    let body = if let Some(path) = &request.file {
        fs::read_to_string(path)
            .map_err(|error| format!("cannot read Rust harness '{}': {error}", path.display()))?
    } else if !generated.is_empty() {
        generated.to_owned()
    } else {
        return Err("supply --harness-file with Rust #[kani::proof] harnesses or enable contracts with verifiable functions".into());
    };
    fs::write(root.join("src/cdt_proofs.rs"), body).map_err(|error| error.to_string())?;
    use std::io::Write;
    let mut entry = fs::OpenOptions::new()
        .append(true)
        .open(root.join("src/main.rs"))
        .map_err(|error| error.to_string())?;
    writeln!(
        entry,
        "\n#[allow(unexpected_cfgs)]\n#[cfg(kani)]\nmod cdt_proofs;"
    )
    .map_err(|error| error.to_string())
}
