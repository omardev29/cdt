//! A second, deliberately small interpretation of checked IR. Do not call
//! the production Rust emitter here. Intermediate integers are widened
//! before each operation and independently range-checked before reuse.
use super::contracts::scalar;
use crate::ir::{
    Expression, ExpressionKind as E, Function, Literal, Native, Operator as Op, Statement,
    StatementKind as S, Type,
};
use std::fmt::Write;

const LIMIT: &str = "--verify-ir requires a pure int/bool function with scalar bindings and explicit returns on all branches";

// Admit a call only once every transitive callee has an independent
// interpretation. A cycle or unknown target never reaches this fixed point.
fn result_type(t: Type) -> Option<String> {
    match t {
        Type::INT => Some("i64".into()),
        Type::Bool => Some("bool".into()),
        Type::Result(a, b) if scalar(a.ty()) && scalar(b.ty()) => Some(format!(
            "Result<{},{}>",
            result_type(a.ty())?,
            result_type(b.ty())?
        )),
        _ => None,
    }
}
pub(super) fn references(p: &crate::ir::Program) -> (std::collections::BTreeSet<String>, String) {
    let modes = p
        .functions
        .iter()
        .map(|f| (f.symbol.clone(), f.modes.clone()))
        .collect();
    let mut pending = Vec::new();
    for f in &p.functions {
        if f.asynchronous
            || f.variadic
            || f.captures != 0
            || f.modes.contains(&crate::ir::UseMode::Modify)
            || result_type(f.result).is_none()
            || f.parameters.iter().any(|(_, t)| !scalar(*t))
            || !f.errors.is_empty()
            || !p.globals.is_empty()
        {
            continue;
        }
        let Some(body) = block(&f.body) else { continue };
        let mut calls = vec![];
        crate::semantics::visit(&f.body, &modes, |e| {
            if let E::Call { symbol, .. } = &e.kind {
                calls.push(symbol.clone())
            }
        });
        pending.push((f, body, calls));
    }
    let mut ready = std::collections::BTreeSet::new();
    let mut code = String::new();
    let ty = |t| if t == Type::Bool { "bool" } else { "i64" };
    loop {
        let n = ready.len();
        pending.retain(|(f, body, calls)| {
            if !calls.iter().all(|s| ready.contains(s)) {
                return true;
            }
            let args = f
                .parameters
                .iter()
                .map(|(s, t)| format!("mut model_{s}:{}", ty(*t)))
                .collect::<Vec<_>>()
                .join(",");
            writeln!(
                code,
                "fn reference_{}({args})->{} {{ {body} }}",
                f.symbol,
                result_type(f.result).unwrap()
            )
            .unwrap();
            ready.insert(f.symbol.clone());
            false
        });
        if n == ready.len() {
            break;
        }
    }
    (ready, code)
}

fn local(ty: Type) -> bool {
    result_type(ty).is_some() || matches!(ty,Type::Fixed(t,_)|Type::Array(t) if scalar(t.ty()))
}

pub fn compare(function: &Function, call: &str, out: &mut String) -> Result<(), String> {
    if result_type(function.result).is_none()
        || function.parameters.iter().any(|(_, ty)| !scalar(*ty))
        || !function.errors.is_empty()
    {
        return Err(LIMIT.into());
    }
    for (i, (symbol, _)) in function.parameters.iter().enumerate() {
        writeln!(out, "let mut model_{symbol} = arg_{i};").unwrap();
    }
    let expected = block(&function.body).ok_or(LIMIT)?;
    writeln!(out,"let expected = {{ {expected} }};
        let actual = match {call} {{ Ok(value)=>value, Err(_)=>panic!(\"unexpected error from generated Rust\") }};
        kani::cover!(true, \"IR comparison reached\");
        assert!(expected == actual, \"IR and generated Rust disagree\");").unwrap();
    Ok(())
}

pub(super) fn block(body: &[Statement]) -> Option<String> {
    let mut code = String::new();
    code.push_str("'reference: { let mut model_fuel = 4096u32;\n");
    let (last, prefix) = body.split_last()?;
    statements(prefix, &mut code)?;

    match &last.kind {
        S::Return(Some(value)) => code.push_str(&expression(value)?),
        S::If { arms, alternative } => {
            for (condition, arm) in arms {
                write!(
                    code,
                    "if {} {{ {} }} else ",
                    expression(condition)?,
                    block(arm)?
                )
                .unwrap();
            }
            write!(code, "{{ {} }}", block(alternative)?).unwrap();
        }
        _ => return None,
    }
    code.push('}');
    Some(code)
}

// Bound reference execution before invoking the candidate. A failed
// reference cannot contribute a successful sample or a Kani proof.
const STEP: &str =
    "assert!(model_fuel>0, \"IR reference iteration bound exceeded\"); model_fuel-=1;\n";
fn statements(prefix: &[Statement], code: &mut String) -> Option<()> {
    for statement in prefix {
        match &statement.kind {
            S::Return(Some(x)) => writeln!(code, "break 'reference {};", expression(x)?).unwrap(),
            S::Bind { symbol, value, .. } if local(value.ty) => {
                writeln!(code, "let mut model_{symbol} = {};", expression(value)?).unwrap();
            }
            S::Assign { symbol, value } if scalar(value.ty) => {
                writeln!(code, "model_{symbol} = {};", expression(value)?).unwrap();
            }
            S::AssignIndex {
                owner,
                index,
                value,
                previous: None,
            } if local(owner.ty) && index.ty == Type::INT => {
                let E::Load(name) = &owner.kind else {
                    return None;
                };
                writeln!(
                    code,
                    "{{ let index=usize::try_from({}).unwrap(); model_{name}[index]={}; }}",
                    expression(index)?,
                    expression(value)?
                )
                .unwrap();
            }
            S::While { condition, body } => {
                writeln!(code, "while {} {{", expression(condition)?).unwrap();
                code.push_str(STEP);
                statements(body, code)?;
                code.push_str("}\n");
            }
            S::For {
                symbol,
                iterable,
                end: Some(end),
                body,
                pair: None,
            } if iterable.ty == Type::INT && end.ty == Type::INT => {
                writeln!(
                    code,
                    "for model_{symbol} in ({})..({}) {{",
                    expression(iterable)?,
                    expression(end)?
                )
                .unwrap();
                code.push_str(STEP);
                statements(body, code)?;
                code.push_str("}\n");
            }
            S::If { arms, alternative } => {
                for (test, arm) in arms {
                    writeln!(code, "if {} {{", expression(test)?).unwrap();
                    statements(arm, code)?;
                    code.push_str("}else ");
                }
                code.push('{');
                statements(alternative, code)?;
                code.push('}');
            }
            // Domain assumptions and actual checks are in the harness and
            // instrumented function. They are not reference computations.
            S::Discard(Expression {
                kind: E::Native(Native::ContractRequires | Native::ContractEnsures, ..),
                ..
            }) => {}
            _ => return None,
        }
    }

    Some(())
}
fn expression(expr: &Expression) -> Option<String> {
    if !local(expr.ty) {
        return None;
    }
    let narrow = |code: String| format!("i64::try_from({code}).expect(\"IR integer overflow\")");
    Some(match &expr.kind {
        E::Literal(Literal::Integer(n)) => format!("({n}i64)"),
        E::Literal(Literal::Boolean(b)) => b.to_string(),
        E::Load(name) => format!("model_{name}"),
        E::Construct(tag, Some(value)) if matches!(expr.ty, Type::Result(..)) => {
            let ctor = match tag {
                crate::ir::Tag::Ok => "Ok",
                crate::ir::Tag::Err => "Err",
                _ => return None,
            };
            format!(
                "{}::{ctor}({})",
                result_type(expr.ty)?.replace("Result<", "Result::<"),
                expression(value)?
            )
        }
        E::Array(xs) | E::Fixed(xs) if !xs.is_empty() => format!(
            "[{}]",
            xs.iter()
                .map(expression)
                .collect::<Option<Vec<_>>>()?
                .join(",")
        ),
        E::RangeIndex(a, i) | E::ProvenIndex(a, i) if local(a.ty) && i.ty == Type::INT => format!(
            "({})[usize::try_from({}).unwrap()]",
            expression(a)?,
            expression(i)?
        ),
        E::Scoped {
            temporary,
            argument,
            body,
        } => format!(
            "{{let model_{temporary}={}; {} }}",
            expression(argument)?,
            expression(body)?
        ),
        E::Call {
            mode: crate::ir::CallMode::Sync,
            symbol,
            evaluated,
            fixed,
            variadic: None,
        } => {
            let mut out = String::from("{");
            for (s, x) in evaluated {
                write!(out, "let model_{s}={};", expression(x)?).unwrap();
            }
            let args = fixed
                .iter()
                .map(expression)
                .collect::<Option<Vec<_>>>()?
                .join(",");
            format!("{out} reference_{symbol}({args}) }}")
        }
        E::Unary(op, x) => {
            let x = expression(x)?;
            match op {
                Op::Not => format!("(!{x})"),
                Op::Complement => format!("(!{x})"),
                Op::Subtract => narrow(format!("-i128::from({x})")),
                Op::Add => x,
                _ => return None,
            }
        }
        E::Binary(left, op, right) => {
            let (a, b) = (expression(left)?, expression(right)?);
            let operator = match op {
                Op::Add => "+",
                Op::Subtract => "-",
                Op::Multiply => "*",
                Op::Divide => "/",
                Op::Remainder => "%",
                Op::BitAnd => "&",
                Op::BitOr => "|",
                Op::BitXor => "^",
                Op::And => "&&",
                Op::Or => "||",
                Op::Equal | Op::Xnor => "==",
                Op::NotEqual | Op::Xor => "!=",
                Op::Nor => return Some(format!("(!({a} || {b}))")),
                Op::Less => "<",
                Op::LessEqual => "<=",
                Op::Greater => ">",
                Op::GreaterEqual => ">=",
                _ => return None,
            };
            if expr.ty == Type::INT {
                narrow(format!("i128::from({a}) {operator} i128::from({b})"))
            } else {
                format!("({a} {operator} {b})")
            }
        }
        E::Select { condition, yes, no } => format!(
            "(if {} {{ {} }} else {{ {} }})",
            expression(condition)?,
            expression(yes)?,
            expression(no)?
        ),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use crate::{backend::rust, cli::Runtime, driver::scratch::Scratch, semantics, syntax};
    use std::{fs, process::Command};

    #[test]
    #[ignore = "requires Kani 0.68.0"]
    fn detects_corrupted_rust_return_value() {
        let source = "func echo(x: int) -> int:\n\treturn x\nfunc main() -> void:\n\treturn\n";
        let ast = syntax::parse(source, false, false, 0, &Default::default()).unwrap();
        let catalog = Default::default();
        let program = semantics::check(ast, &catalog, false).unwrap();
        let emission = rust::emit(
            &program,
            false,
            Runtime::Hosted,
            [(0, "echo.cdt".into(), source)],
            &catalog,
            true,
        );
        let mut harness =
            String::from("mod tests { #[kani::proof] fn check() { let arg_0:i64 = kani::any();\n");
        super::compare(&program.functions[0], "super::fn_0(arg_0)", &mut harness).unwrap();
        harness.push_str("} }");
        let corrupted = emission
            .source
            .replace("return Ok(v_x_0);", "return Ok(0_i64);");
        assert_ne!(corrupted, emission.source);
        let dir = Scratch::new(&std::env::temp_dir()).unwrap();
        fs::write(dir.path().join("mutation.rs"), corrupted + &harness).unwrap();
        let output = Command::new("kani")
            .arg("mutation.rs")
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
                && detail.contains("IR and generated Rust disagree")
                && detail.contains("VERIFICATION:- FAILED"),
            "{detail}"
        );
    }
}
