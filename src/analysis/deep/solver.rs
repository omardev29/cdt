//! No Rust dependencies or shell interpolation. Only compiler-generated SMT
//! identifiers are sent to the solver. Unknown, missing and malformed replies fail closed.
use super::*;
use std::{
    io::Write,
    process::{Command, Stdio},
};
pub struct Goal {
    pub at: Position,
    pub formula: String,
    pub message: String,
    pub feasible: bool,
}
#[derive(Default)]
pub struct Solver {
    pub declarations: String,
    pub goals: Vec<Goal>,
    pub bytes: usize,
}
fn execute(input: &str) -> Result<String, String> {
    let mut child = Command::new("z3")
        .args(["-in", "-smt2", "-T:30"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut stdin = child.stdin.take().unwrap();
    let bytes = input.as_bytes().to_vec();
    let writer = std::thread::spawn(move || stdin.write_all(&bytes));
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    writer
        .join()
        .map_err(|_| "solver input failed")?
        .map_err(|e| e.to_string())?;
    if !output.status.success() || !output.stderr.is_empty() {
        return Err(format!(
            "Z3 failed: {} {}",
            String::from_utf8_lossy(&output.stderr),
            String::from_utf8_lossy(&output.stdout)
                .chars()
                .take(400)
                .collect::<String>()
        ));
    }
    String::from_utf8(output.stdout).map_err(|e| e.to_string())
}
impl Solver {
    pub fn check(&self, at: Position) -> Result<(), Diagnostic> {
        let fail = |msg: String| Diagnostic::new(at, msg);
        let version = Command::new("z3")
            .arg("-version")
            .output()
            .map_err(|_| fail("-fanalyze-ultra requires Z3 4.8.12 on PATH".into()))?;
        if !version.status.success()
            || !String::from_utf8_lossy(&version.stdout).starts_with("Z3 version 4.8.12 ")
        {
            return Err(fail("unsupported solver; install Z3 4.8.12 on PATH".into()));
        }
        let mut query = format!(
            "(set-option :timeout 3000)\n{}(check-sat)\n",
            self.declarations
        );
        for g in &self.goals {
            query.push_str(&format!(
                "(push)\n(assert {})\n(check-sat)\n(pop)\n",
                g.formula
            ));
        }
        let output = execute(&query).map_err(fail)?;
        let mut lines = output.lines();
        if lines.next() != Some("sat") {
            return Err(fail(
                "could not establish consistent SMT input domains".into(),
            ));
        }
        for g in &self.goals {
            let answer = lines.next();
            if answer == Some(if g.feasible { "sat" } else { "unsat" }) {
                continue;
            }
            let status = match (answer, g.feasible) {
                (Some("sat"), false) => "SMT found a violating state",
                (Some("unsat"), true) => "inconsistent assumptions",
                _ => "SMT result inconclusive or timed out",
            };
            return Err(Diagnostic::new(g.at,format!("-fanalyze-ultra: {status}: {}",g.message)).with_help("guard the operation, strengthen the input domain or supply a loop invariant"));
        }
        if lines.next().is_some() {
            return Err(fail("unexpected SMT output".into()));
        }
        Ok(())
    }
}
