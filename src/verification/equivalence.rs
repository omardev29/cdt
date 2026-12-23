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

pub fn compare(function: &Function, call: &str, out: &mut String) -> Result<(), String> {
    if !scalar(function.result)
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
    code.push_str("let mut model_fuel = 4096u32;\n");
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
    Some(code)
}

// Bound reference execution before invoking the candidate. A failed
// reference cannot contribute a successful sample or a Kani proof.
const STEP: &str =
    "assert!(model_fuel>0, \"IR reference iteration bound exceeded\"); model_fuel-=1;\n";
fn statements(prefix: &[Statement], code: &mut String) -> Option<()> {
    for statement in prefix {
        match &statement.kind {
            S::Bind { symbol, value, .. } if scalar(value.ty) => {
                writeln!(code, "let mut model_{symbol} = {};", expression(value)?).unwrap();
            }
            S::Assign { symbol, value } if scalar(value.ty) => {
                writeln!(code, "model_{symbol} = {};", expression(value)?).unwrap();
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
    if !scalar(expr.ty) {
        return None;
    }
    let narrow = |code: String| format!("i64::try_from({code}).expect(\"IR integer overflow\")");
    Some(match &expr.kind {
        E::Literal(Literal::Integer(n)) => format!("({n}i64)"),
        E::Literal(Literal::Boolean(b)) => b.to_string(),
        E::Load(name) => format!("model_{name}"),
        E::Unary(op, x) => {
            let x = expression(x)?;
            match op {
                Op::Not => format!("(!{x})"),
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
                Op::Equal => "==",
                Op::NotEqual => "!=",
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
