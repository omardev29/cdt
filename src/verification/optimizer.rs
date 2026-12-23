//! Translation validation of one optimization run. Embed the complete
//! unoptimized emission in the proof module, keeping both call graphs
//! independent, including precondition helpers and index checks.
use super::{
    automatic::Generated,
    contracts::{Contract, scalar},
};
use crate::{
    backend::rust::Emission,
    ir::{CallMode, ExpressionKind as E, Native, Program, Type, UseMode},
    semantics,
};
use std::{
    collections::{HashMap, HashSet},
    fmt::Write,
};

pub struct Baseline {
    symbol: String,
    source: String,
    modules: std::collections::BTreeSet<&'static str>,
}

fn validate(program: &Program, root: &str) -> Result<(), String> {
    let modes = program
        .functions
        .iter()
        .map(|f| (f.symbol.clone(), f.modes.clone()))
        .collect();
    let mut pending = vec![root.to_owned()];
    let mut seen = HashSet::new();
    if !program.globals.is_empty() {
        return Err("--verify-opt excludes module state".into());
    }
    while let Some(name) = pending.pop() {
        if !seen.insert(name.clone()) {
            continue;
        }
        let f = program
            .functions
            .iter()
            .find(|f| f.symbol == name)
            .ok_or("missing optimizer proof target")?;
        let mut pure = !f.asynchronous
            && !f.variadic
            && f.errors.is_empty()
            && scalar(f.result)
            && !f.modes.contains(&UseMode::Modify);
        semantics::visit(&f.body, &modes, |v| match &v.kind {
            E::Call {
                symbol,
                mode: CallMode::Sync,
                ..
            } => pending.push(symbol.clone()),
            E::Native(
                Native::ContractRequires
                | Native::ContractEnsures
                | Native::ContractInvariant
                | Native::NonEmpty,
                ..,
            ) => {}
            E::Native(..) | E::Foreign { .. } | E::Global(_) | E::Call { .. } => pure = false,
            _ => {}
        });
        if !pure {
            return Err(format!(
                "--verify-opt requires deterministic synchronous scalar results without observable effects ({name})"
            ));
        }
    }
    Ok(())
}

pub fn baseline(
    program: &Program,
    names: &[String],
    contracts: &HashMap<usize, Contract>,
    name: &str,
    rust: Emission,
) -> Result<Baseline, String> {
    let ids = names
        .iter()
        .enumerate()
        .filter_map(|(id, n)| (n == name).then_some(id))
        .collect::<Vec<_>>();
    let [id] = ids.as_slice() else {
        return Err("--verify-opt needs one unambiguous function name".into());
    };
    let symbol = format!("fn_{id}");
    validate(program, &symbol)?;
    let f = program
        .functions
        .iter()
        .find(|f| f.symbol == symbol)
        .ok_or("expected concrete function")?;
    let mut source = rust.source;
    let harness = contracts
        .get(id)
        .map(|c| c.name.clone())
        .unwrap_or_else(|| format!("optimizer_{symbol}"));
    writeln!(source, "\n#[kani::proof]\nfn {harness}() {{").unwrap();
    let mut args = vec![];
    for (index, (_, ty)) in f.parameters.iter().enumerate() {
        let scalar_type = |ty| match ty {
            Type::INT => Ok("i64"),
            Type::Bool => Ok("bool"),
            _ => Err("--verify-opt supports int, bool and fixed arrays of either"),
        };
        let storage = match ty {
            Type::Fixed(item, n) => format!("[{}; {n}]", scalar_type(item.ty())?),
            _ => scalar_type(*ty)?.into(),
        };
        writeln!(source, "let a{index}: {storage} = kani::any();").unwrap();
        args.push(format!("a{index}"));
    }
    let args = args.join(", ");
    if let Some(contract) = contracts.get(id) {
        for helper in &contract.assumptions {
            writeln!(source,"kani::assume(match self::fn_{helper}({args}) {{Ok(b)=>b, Err(_)=>panic!(\"precondition evaluation failed\")}});").unwrap();
        }
    }
    writeln!(source,r#"kani::cover!(true, "optimizer input domain is reachable");
    let before=match self::{symbol}({args}) {{Ok(n)=>n, Err(_)=>panic!("error before optimization")}};
    let after=match super::{symbol}({args}) {{Ok(n)=>n, Err(_)=>panic!("error after optimization")}};
    kani::cover!(true, "optimizer comparison reached");
    assert!(before == after, "cdt optimizer changed the result");
}}"#).unwrap();
    Ok(Baseline {
        symbol,
        source,
        modules: rust.std_modules,
    })
}

impl Baseline {
    pub fn finish(self, program: &Program, rust: &Emission) -> Result<Generated, String> {
        validate(program, &self.symbol)?;
        if !self.modules.is_subset(&rust.std_modules) {
            return Err(
                "optimizer changed library features required by the reference build".into(),
            );
        }
        Ok(Generated {
            source: self.source,
            text_inputs: false,
            harnesses: vec![],
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        backend::rust,
        cli::Runtime,
        driver::scratch::Scratch,
        ir::{ExpressionKind as E, Literal, Program, StatementKind as S},
        semantics, syntax,
    };
    use std::{fs, process::Command};

    #[test]
    #[ignore = "requires Kani 0.68.0"]
    fn detects_corrupted_constant_folding() {
        let source = "func calc(x: int) -> int:\n\tauto n = 1\n\treturn n + 2\nfunc main() -> void:\n\treturn\n";
        let ast = syntax::parse(source, false, false, 0, &Default::default()).unwrap();
        let catalog = Default::default();
        let mut program = semantics::check(ast, &catalog, false).unwrap();
        let emit = |p: &Program| {
            rust::emit(
                p,
                false,
                Runtime::Hosted,
                [(0, "calc.cdt".into(), source)],
                &catalog,
                true,
            )
        };
        let reference = super::baseline(
            &program,
            &["calc".into()],
            &Default::default(),
            "calc",
            emit(&program),
        )
        .unwrap();
        crate::optimize::run(&mut program, "3");
        let S::Return(Some(value)) = &mut program.functions[0].body.last_mut().unwrap().kind else {
            panic!("expected a return")
        };
        assert!(matches!(value.kind, E::Literal(Literal::Integer(3))));
        value.kind = E::Literal(Literal::Integer(4));
        let candidate = emit(&program);
        let proof = reference.finish(&program, &candidate).unwrap();
        let dir = Scratch::new(&std::env::temp_dir()).unwrap();
        fs::write(
            dir.path().join("main.rs"),
            candidate.source + "\nmod cdt_proofs;\n",
        )
        .unwrap();
        fs::write(dir.path().join("cdt_proofs.rs"), proof.source).unwrap();
        let output = Command::new("kani")
            .arg("main.rs")
            .current_dir(dir.path())
            .output()
            .unwrap();
        let detail = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            !output.status.success()
                && detail.contains("cdt optimizer changed the result")
                && detail.contains("VERIFICATION:- FAILED"),
            "{detail}"
        );
    }
}
