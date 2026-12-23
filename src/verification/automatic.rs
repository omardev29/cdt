//! Build proof roots from resolved IR calls, including callers without contracts.
use super::{contracts::Contract, kani::Request};
use crate::{
    ir::{ExpressionKind as E, Function, Native, Program, Type, UseMode},
    semantics,
};
use std::{
    collections::{HashMap, HashSet},
    fmt::Write,
};

pub const MAX_LEN: usize = 4;

#[derive(Default)]
pub struct Generated {
    pub source: String,
    pub harnesses: Vec<String>,
    pub text_inputs: bool,
}

pub fn generate(
    program: &Program,
    contracts: &HashMap<usize, Contract>,
    request: &Request,
    names: &[String],
) -> Result<Generated, String> {
    let modes = program
        .functions
        .iter()
        .map(|f| (f.symbol.clone(), f.modes.clone()))
        .collect();
    let mut edges = HashMap::<String, HashSet<String>>::new();
    let mut required = HashSet::new();
    for (&id, contract) in contracts {
        if !contract.assumptions.is_empty() {
            required.insert(format!("fn_{id}"));
        }
    }
    let entry = "cdt_entry";
    for (symbol, body) in program
        .functions
        .iter()
        .map(|f| (f.symbol.as_str(), &f.body))
        .chain([(entry, &program.body), (entry, &program.globals)])
    {
        semantics::visit(body, &modes, |expr| match &expr.kind {
            E::Call { symbol: callee, .. } => {
                edges
                    .entry(symbol.into())
                    .or_default()
                    .insert(callee.clone());
            }
            E::Native(Native::ContractInvariant, ..) => {
                required.insert(symbol.to_owned());
            }
            _ => {}
        });
    }
    loop {
        let before = required.len();
        for (caller, callees) in &edges {
            if !callees.is_disjoint(&required) {
                required.insert(caller.clone());
            }
        }
        if before == required.len() {
            break;
        }
    }
    let mut harnesses = vec![];
    let mut proofs = String::new();
    let mut selected = 0;
    let mut text_inputs = false;
    for function in &program.functions {
        let symbol = &function.symbol;
        let id = symbol
            .strip_prefix("fn_")
            .and_then(|s| s.parse::<usize>().ok());
        let contract = id.and_then(|id| contracts.get(&id));
        let source = id.and_then(|id| names.get(id));
        if let Some(target) = &request.ir {
            if source != Some(target) {
                continue;
            }
            selected += 1;
        } else if contract.is_none() && !required.contains(symbol) {
            continue;
        }
        let name = if request.ir.is_some() && contract.is_none() {
            format!("equivalence_{symbol}")
        } else if let Some(c) = contract {
            c.name.clone()
        } else {
            format!(
                "caller_{}_{}",
                source
                    .map_or("internal", String::as_str)
                    .replace(|c: char| !c.is_ascii_alphanumeric(), "_"),
                symbol
            )
        };
        if function.asynchronous || function.variadic {
            return Err(format!(
                "{name} needs a manual --harness-file for async or variadic parameters"
            ));
        }
        harnesses.push(name.clone());
        writeln!(proofs, "#[kani::proof]\nfn {name}() {{").unwrap();
        if !program.globals.is_empty() {
            proofs.push_str("assert!(super::cdt_verify_globals().is_ok());\n");
        }
        let mut args = Vec::new();
        for (i, (_, ty)) in function.parameters.iter().enumerate() {
            text_inputs |= matches!(ty, Type::Str | Type::String);
            let arg = format!("arg_{i}");
            let value = symbolic(*ty, program).ok_or_else(|| {
                format!("{name} cannot synthesize {ty} inputs, supply --harness-file")
            })?;
            writeln!(proofs, "let mut {arg} = {value};").unwrap();
            args.push(arg);
        }
        if let Some(c) = contract {
            for id in &c.assumptions {
                let helper = program
                    .functions
                    .iter()
                    .find(|f| f.symbol == format!("fn_{id}"))
                    .ok_or("missing precondition helper")?;
                let arguments = arguments(helper, &args);
                writeln!(proofs,"kani::assume(match super::fn_{id}({arguments}) {{ Ok(value) => value, Err(_) => panic!(\"unexpected error in @requires\") }});").unwrap();
            }
        }
        proofs.push_str("kani::cover!(true, \"C∆ contract assumptions are satisfiable\");\n");
        let arguments = arguments(function, &args);
        let call = format!("super::{symbol}({arguments})");
        if request.ir.is_some() {
            let (eligible, helpers) = super::equivalence::references(program);
            if !eligible.contains(symbol) {
                return Err("--verify-ir requires a pure int/bool function with an acyclic modeled call graph".into());
            }
            proofs.push_str(&helpers);
            super::equivalence::compare(function, &call, &mut proofs)?;
        } else {
            writeln!(proofs, "let _ = {call};").unwrap();
        }
        proofs.push_str("}\n");
    }
    if request.ir.is_some() && selected != 1 {
        return Err("--verify-ir needs one unambiguous concrete function name".into());
    }
    if request.ir.is_none() && required.contains(entry) {
        harnesses.push("caller_main".into());
        proofs.push_str("#[kani::proof]\nfn caller_main() { let _ = super::cdt_entry(); }\n");
    }
    Ok(Generated {
        harnesses,
        source: proofs,
        text_inputs,
    })
}

fn arguments(function: &Function, args: &[String]) -> String {
    function
        .parameters
        .iter()
        .zip(&function.modes)
        .zip(args)
        .map(|(((_, ty), mode), arg)| match mode {
            UseMode::Modify => format!("&mut {arg}"),
            UseMode::Read if ty.owned() || *ty == Type::Str => format!("&{arg}"),
            _ => arg.clone(),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn symbolic(ty: Type, program: &Program) -> Option<String> {
    let scalar = |ty| match ty {
        Type::INT => Some("i64"),
        Type::Bool => Some("bool"),
        _ => None,
    };
    Some(match ty {
        Type::Array(a) => format!(
            "{{ let n:usize=kani::any(); kani::assume(n<={MAX_LEN}); let data:[{};{MAX_LEN}]=kani::any(); data[..n].to_vec() }}",
            scalar(a.ty())?
        ),
        Type::Fixed(a, n) => format!("kani::any::<[{};{n}]>()", scalar(a.ty())?),
        Type::String | Type::Str => {
            // A fixed-size UTF-8 validator gives CBMC a smaller search space.
            // Every valid shorter string can be padded with NUL bytes.
            // Reject incomplete prefixes before the reachability objective.
            format!(
                "{{ let n:usize=kani::any(); kani::assume(n<={MAX_LEN}); let data:[u8;{MAX_LEN}]=kani::any(); let Ok(valid)=std::str::from_utf8(&data) else {{return;}}; let Some(text)=valid.get(..n) else {{return;}}; text.to_owned() }}"
            )
        }
        Type::Class(id) => {
            let class = program.classes.iter().find(|c| c.id == id)?;
            let fields = class
                .fields
                .iter()
                .map(|(name, ty)| Some(format!("{name}:kani::any::<{}>()", scalar(*ty)?)))
                .collect::<Option<Vec<_>>>()?;
            format!("super::CdtClass{id}{{ {} }}", fields.join(","))
        }
        _ => format!("kani::any::<{}>()", scalar(ty)?),
    })
}
