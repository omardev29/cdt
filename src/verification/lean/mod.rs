//! Translate checked IR before optimization. Each proof starts from one
//! contract and expands pure, acyclic callees on the paths where they run.
mod expression;
mod flow;
pub mod generator;

use super::contracts::{Contract, scalar};
use crate::{
    diagnostics::{Diagnostic, Position},
    ir::{Function, Program, Type, UseMode},
};
use std::{
    collections::{BTreeMap, HashMap},
    fmt::Write,
};

type Env = BTreeMap<String, String>;
type Checked<T> = Result<T, Diagnostic>;

fn unsupported(at: Position) -> Diagnostic {
    Diagnostic::new(
        at,
        "Lean export requires pure, acyclic int/bool or plain class computations with supported operators and returning branches",
    )
}

struct Proof<'a> {
    program: &'a Program,
    active: Vec<String>,
    assumptions: Vec<String>,
    goals: Vec<String>,
    hints: std::collections::BTreeSet<u128>,
    products: Vec<(String, String)>,
    call: String,
    ensures: bool,
    steps: usize,
}

fn sort(ty: Type, at: Position, program: &Program) -> Checked<String> {
    Ok(match ty {
        Type::INT => "Int".into(),
        Type::Bool => "Bool".into(),
        Type::Class(id)
            if program
                .classes
                .iter()
                .any(|c| c.id == id && c.fields.iter().all(|(_, t)| scalar(*t))) =>
        {
            format!("Record{id}")
        }
        _ => return Err(unsupported(at)),
    })
}

pub fn export(
    program: &Program,
    names: &[String],
    contracts: &HashMap<usize, Contract>,
) -> Checked<String> {
    if contracts.is_empty() {
        return Err(Diagnostic::new(
            Position { line: 1, column: 1 },
            "Lean export needs a contracted function",
        ));
    }
    let mut lean = include_str!("preamble.lean").to_owned();
    for class in &program.classes {
        if class.fields.iter().all(|(_, t)| scalar(*t)) {
            writeln!(lean, "\nstructure Record{} where", class.id).unwrap();
            for (field, ty) in &class.fields {
                writeln!(
                    lean,
                    "  {field} : {}",
                    if *ty == Type::INT { "Int" } else { "Bool" }
                )
                .unwrap();
            }
        }
    }
    for (id, source) in names
        .iter()
        .enumerate()
        .filter(|(id, _)| contracts.contains_key(id))
    {
        let function = program
            .functions
            .iter()
            .find(|f| f.symbol == format!("fn_{id}"))
            .ok_or_else(|| Diagnostic::new(Position { line: 1, column: 1 }, "missing Lean root"))?;
        let name = format!(
            "cdt_{}_{id}",
            source.replace(|c: char| !c.is_ascii_alphanumeric(), "_")
        );
        let mut binders = vec![];
        let mut args = vec![];
        let mut assumptions = vec![];
        for (i, (_, ty)) in function.parameters.iter().enumerate() {
            let arg = format!("arg{i}");
            binders.push(format!(
                "({arg} : {})",
                sort(*ty, function.position, program)?
            ));
            match ty {
                &Type::INT => assumptions.push(format!("InI64 {arg}")),
                Type::Class(id) => {
                    for (field, t) in &program.classes.iter().find(|c| c.id == *id).unwrap().fields
                    {
                        if *t == Type::INT {
                            assumptions.push(format!("InI64 {arg}.{field}"));
                        }
                    }
                }
                _ => {}
            }
            args.push(arg);
        }
        let call = format!("({name} {})", args.join(" "));
        let mut proof = Proof {
            program,
            active: vec![],
            assumptions,
            goals: vec![],
            hints: Default::default(),
            products: vec![],
            call,
            ensures: false,
            steps: 0,
        };
        let body = proof.apply(function, args, "")?;
        if !proof.ensures {
            return Err(Diagnostic::new(
                function.position,
                "Lean export needs at least one @ensures per contracted function",
            ));
        }
        let binders = binders.join(" ");
        writeln!(
            lean,
            "\ndef {name} {binders} : {} := {body}\n",
            sort(function.result, function.position, program)?
        )
        .unwrap();
        if function.result == Type::INT {
            proof.goals.push(format!("InI64 {}", proof.call));
        }
        let hypotheses = proof
            .assumptions
            .iter()
            .enumerate()
            .map(|(i, h)| format!("(h{i} : {h})"))
            .collect::<Vec<_>>()
            .join(" ");
        writeln!(
            lean,
            "theorem {name}_contract {binders} {hypotheses} : {} := by",
            proof.goals.join(" ∧ ")
        )
        .unwrap();
        writeln!(
            lean,
            "  simp [{name}, InI64] at *\n  all_goals repeat' split"
        )
        .unwrap();
        for (i, (a, b)) in proof.products.iter().enumerate() {
            if a == b {
                writeln!(lean, "  all_goals have hs{i} := squarePos {a}").unwrap();
            }
            // Candidate magnitudes are hints only. Lean discharges each one
            // from the actual hypotheses before it can bound the product.
            for (side, x) in [("x", a), ("y", b)] {
                writeln!(lean, "  all_goals first").unwrap();
                for n in proof.hints.iter().copied().take(12).chain([3037000499]) {
                    writeln!(
                        lean,
                        "    | have h{side}{i} : Int.natAbs {x} ≤ {n} := by omega"
                    )
                    .unwrap();
                }
                writeln!(lean, "    | skip").unwrap();
            }
            writeln!(
                lean,
                "  all_goals try have hm{i} := mulBound {a} {b} hx{i} hy{i}"
            )
            .unwrap();
            writeln!(lean,"  all_goals try have hp{i} := Int.mul_nonneg (show 0 ≤ {a} by omega) (show 0 ≤ {b} by omega)").unwrap();
        }
        lean.push_str("  all_goals try simp [InI64] at *\n  all_goals omega\n");
    }
    lean.push_str("\nend Cdelta\n");
    Ok(lean)
}

impl<'a> Proof<'a> {
    fn apply(&mut self, f: &'a Function, args: Vec<String>, guard: &str) -> Checked<String> {
        if self.active.contains(&f.symbol)
            || self.active.len() >= 64
            || f.asynchronous
            || f.variadic
            || !f.errors.is_empty()
            || f.parameters.len() != args.len()
            || f.modes.contains(&UseMode::Modify)
        {
            return Err(unsupported(f.position));
        }
        sort(f.result, f.position, self.program)?;
        let env = f
            .parameters
            .iter()
            .zip(args)
            .map(|((name, _), arg)| (name.clone(), arg))
            .collect();
        self.active.push(f.symbol.clone());
        let result = self.block(&f.body, env, guard, f.position)?;
        self.active.pop();
        Ok(result)
    }

    fn goal(&mut self, guard: &str, obligation: String) {
        self.goals.push(format!("({guard}{obligation})"));
    }
}
