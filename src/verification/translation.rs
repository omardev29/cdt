//! Keep a reference from pre-optimization IR. Compare directly with the
//! candidate after cdt optimization and Rust emission.
use super::{contracts::Contract, equivalence};
use crate::ir::{Program, Type};
use std::{collections::HashMap, fmt::Write};

#[derive(Default)]
pub struct Plan {
    pub schedule: Option<super::schedules::Schedule>,
    pub tests: String,
    pub harnesses: Vec<String>,
    pub text_inputs: bool,
    pub proofs: String,
    pub checked: Vec<String>,
    pub skipped: Vec<String>,
}
pub fn plan(p: &Program, names: &[String], contracts: &HashMap<usize, Contract>) -> Plan {
    let mut plan = Plan::default();
    let (ready, helpers) = equivalence::references(p);
    plan.tests = helpers.clone();
    plan.proofs = helpers;
    for f in &p.functions {
        let Some(id) = f
            .symbol
            .strip_prefix("fn_")
            .and_then(|n| n.parse::<usize>().ok())
        else {
            plan.skipped.push(f.symbol.clone());
            continue;
        };
        let Some(name) = names.get(id) else { continue }; // generated predicate helper
        let sym = &f.symbol;
        let mut model = String::new();
        if !ready.contains(sym) {
            plan.skipped.push(name.clone());
            continue;
        }
        let Some(expr) = equivalence::block(&f.body) else {
            plan.skipped.push(name.clone());
            continue;
        };
        let mut args = vec![];
        let mut tests = format!(
            "#[test] fn sample_{sym}() {{ let mut checked=0; for sample in 0..{}usize {{\n",
            if f.parameters.is_empty() { 1 } else { 128 }
        );
        let mut proof = format!("#[kani::proof] fn translation_{sym}() {{\n");
        for (i, (s, t)) in f.parameters.iter().enumerate() {
            args.push(format!("arg_{i}"));
            let choices = if *t == Type::Bool {
                "[false,true]"
            } else {
                "[0i64,1,-1,2,-2,3,7,10,16,42,99,100,255,256,1000,10000,i64::MIN,i64::MAX]"
            };
            writeln!(tests,"let values={choices}; let arg_{i}=values[(if sample < values.len() {{sample}} else {{sample.wrapping_mul({}usize).wrapping_add({i})}})%values.len()];",2*i+1).unwrap();
            writeln!(
                proof,
                "let arg_{i}:{}=kani::any();",
                if *t == Type::Bool { "bool" } else { "i64" }
            )
            .unwrap();
            writeln!(model, "let mut model_{s}=arg_{i};").unwrap();
        }
        let args = args.join(",");
        if let Some(contract) = contracts.get(&id) {
            for helper in &contract.assumptions {
                writeln!(
                    tests,
                    "if !matches!(super::fn_{helper}({args}),Ok(true)) {{continue;}}"
                )
                .unwrap();
                writeln!(proof,"kani::assume(match super::fn_{helper}({args}) {{Ok(b)=>b,Err(_)=>panic!(\"invalid domain\")}});").unwrap();
            }
        }
        writeln!(
            tests,
            "{model}
            let expected=match std::panic::catch_unwind(||{{ {expr} }}) {{
                Ok(value)=>value,
                Err(fault)=>{{
                    if fault.downcast_ref::<&str>()==Some(&\"IR reference iteration bound exceeded\") {{continue;}}
                    let candidate=std::panic::catch_unwind(||super::{sym}({args}));
                    assert!(matches!(candidate,Err(ref err) if err.is::<super::CdtFatal>()),\"missing checked rejection in {sym}\");
                    continue;
                }}
            }};
            let Ok(Ok(actual))=std::panic::catch_unwind(||super::{sym}({args})) else {{panic!(\"unexpected translation error in {sym}\")}};
            assert_eq!(expected,actual,\"translation mismatch in {sym}\");
            checked+=1;
        }} assert!(checked>0,\"no valid sample in {sym}\"); }}"
        )
        .unwrap();
        writeln!(
            proof,
            "kani::cover!(true,\"translation input domain reachable\");"
        )
        .unwrap();
        equivalence::compare(f, &format!("super::{sym}({args})"), &mut proof).unwrap();
        proof.push_str("}\n");
        plan.harnesses.push(format!("translation_{sym}"));
        plan.tests.push_str(&tests);
        plan.proofs.push_str(&proof);
        plan.checked.push(name.clone());
    }
    plan
}
