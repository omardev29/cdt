//! Check the exact hosted Rust function against a separate, restricted
//! renderer. Serialize both sides of each accepted instance to Lean.
use super::scalar;
use crate::ir::{
    Expression, ExpressionKind as E, Function, Literal, Operator as O, Program, StatementKind as S,
    Type,
};
use std::{collections::BTreeMap, fmt::Write};

fn term(e: &Expression) -> Option<(String, String)> {
    if !scalar(e.ty) {
        return None;
    }
    let child = term;
    Some(match &e.kind {
        E::Literal(Literal::Integer(n)) => (format!("(.lit ({n}))"), format!("{n}_i64")),
        E::Literal(Literal::Boolean(b)) => (format!("(.lit {})", u8::from(*b)), b.to_string()),
        E::Load(name) => {
            let i = slot(name)?;
            (format!("(.arg {i})"), format!("v_{name}"))
        }
        E::Unary(op, x) => {
            let (a, r) = child(x)?;
            match op {
                O::Add => (a, r),
                O::Subtract => (
                    format!("(.bin .sub (.lit 0) {a})"),
                    format!(
                        r#"({r}).checked_neg().unwrap_or_else(|| cdt_fatal("integer overflow"))"#
                    ),
                ),
                O::Not => (
                    format!("(.branch {a} (.lit 0) (.lit 1))"),
                    format!("!({r})"),
                ),
                _ => return None,
            }
        }
        E::Select { condition, yes, no } => {
            let (c, t) = child(condition)?;
            let (a, x) = child(yes)?;
            let (b, y) = child(no)?;
            (
                format!("(.branch {c} {a} {b})"),
                format!("(if {t} {{ {x} }} else {{ {y} }})"),
            )
        }
        E::Binary(l, op, r) => {
            let (a, x) = child(l)?;
            let (b, y) = child(r)?;
            let (name, symbol) = match op {
                O::Add => ("add", ""),
                O::Subtract => ("sub", ""),
                O::Multiply => ("mul", ""),
                O::Divide => ("div", ""),
                O::Equal | O::Xnor => ("eq", "=="),
                O::NotEqual | O::Xor => ("ne", "!="),
                O::Less => ("lt", "<"),
                O::Greater => ("gt", ">"),
                O::LessEqual => ("le", "<="),
                O::GreaterEqual => ("ge", ">="),
                O::And => {
                    return Some((
                        format!("(.branch {a} {b} (.lit 0))"),
                        format!("(({x}) && ({y}))"),
                    ));
                }
                O::Or => {
                    return Some((
                        format!("(.branch {a} (.lit 1) {b})"),
                        format!("(({x}) || ({y}))"),
                    ));
                }
                O::Remainder => {
                    return Some((
                        format!("(.bin .rem {a} {b})"),
                        format!(
                            r#"{{ let cdt_l = {x}; let cdt_r = {y}; if cdt_r == -1 {{ 0 }} else {{ cdt_l.checked_rem(cdt_r).unwrap_or_else(|| cdt_fatal("integer divisor is zero")) }} }}"#
                        ),
                    ));
                }
                _ => return None,
            };
            let rust = if symbol.is_empty() {
                let failure = if name == "div" {
                    "invalid integer division"
                } else {
                    "integer overflow"
                };
                format!("({x}).checked_{name}({y}).unwrap_or_else(|| cdt_fatal({failure:?}))")
            } else {
                format!("(({x}) {symbol} ({y}))")
            };
            (format!("(.bin .{name} {a} {b})"), rust)
        }
        _ => return None,
    })
}
fn slot(name: &str) -> Option<usize> {
    name.rsplit_once('_')?.1.parse().ok()
}

fn ty(t: Type) -> Option<&'static str> {
    match t {
        Type::Bool => Some("bool"),
        Type::INT => Some("i64"),
        _ => None,
    }
}

// Read only resolved scalar locals, so a store can never alias another
// slot. Unsupported Rust forms cannot silently become an opaque axiom.
fn block(body: &[crate::ir::Statement], depth: usize, out: &mut String) -> Option<String> {
    let pad = "    ".repeat(depth);
    let mut cmds = Vec::new();
    for s in body {
        cmds.push(match &s.kind {
            S::Return(Some(e)) => {
                let (a, r) = term(e)?;
                writeln!(out, "{pad}return Ok({r});").ok()?;
                format!("(.ret {a})")
            }
            S::Bind {
                symbol,
                value,
                mutable,
                global: false,
                shared: false,
            } => {
                let (a, r) = term(value)?;
                let m = if *mutable { "mut " } else { "" };
                writeln!(out, "{pad}let {m}v_{symbol}: {} = {r};", ty(value.ty)?).ok()?;
                format!("(.store {} {a})", slot(symbol)?)
            }
            S::Assign { symbol, value } => {
                let (a, r) = term(value)?;
                writeln!(out, "{pad}v_{symbol} = {r};").ok()?;
                format!("(.store {} {a})", slot(symbol)?)
            }
            S::If { arms, alternative } => {
                let mut tests = Vec::new();
                for (i, (test, arm)) in arms.iter().enumerate() {
                    let (c, r) = term(test)?;
                    let keyword = if i == 0 { "if" } else { "else if" };
                    writeln!(out, "{pad}{keyword} {r} {{").ok()?;
                    tests.push((c, block(arm, depth + 1, out)?));
                    writeln!(out, "{pad}}}").ok()?;
                }
                let mut no = if alternative.is_empty() {
                    ".skip".to_string()
                } else {
                    writeln!(out, "{pad}else {{").ok()?;
                    let code = block(alternative, depth + 1, out)?;
                    writeln!(out, "{pad}}}").ok()?;
                    code
                };
                for (c, yes) in tests.into_iter().rev() {
                    no = format!("(.cond {c} {yes} {no})")
                }
                no
            }
            S::While { condition, body } => {
                let (c, r) = term(condition)?;
                writeln!(out, "{pad}'cdt_loop_@: while {r} {{").ok()?;
                let b = block(body, depth + 1, out)?;
                writeln!(out, "{pad}}}").ok()?;
                format!("(.loop {c} {b})")
            }
            _ => return None,
        })
    }
    Some(
        cmds.into_iter()
            .rev()
            .reduce(|b, a| format!("(.seq {a} {b})"))
            .unwrap_or_else(|| ".skip".into()),
    )
}

fn render(f: &Function) -> Option<(String, String)> {
    if f.asynchronous
        || f.variadic
        || f.captures != 0
        || !f.errors.is_empty()
        || f.modes.contains(&crate::ir::UseMode::Modify)
    {
        return None;
    }
    let params = f
        .parameters
        .iter()
        .map(|(s, t)| Some(format!("v_{s}: {}", ty(*t)?)))
        .collect::<Option<Vec<_>>>()?
        .join(", ");
    let mut rust = format!(
        "fn {}({params}) -> Result<{}, CdtError> {{\n",
        f.symbol,
        ty(f.result)?
    );
    let src = block(&f.body, 1, &mut rust)?;
    rust.push_str("    unreachable!(\"checked that this function exits\")\n}");
    Some((src, rust))
}
fn matches_rust(expected: &str, rust: &str) -> bool {
    let Some((start, _)) = rust
        .lines()
        .enumerate()
        .find(|(_, s)| Some(*s) == expected.lines().next())
    else {
        return false;
    };
    let mut actual = rust.lines().skip(start);
    expected.lines().enumerate().all(|(i, line)| {
        let full = line.replace("cdt_loop_@", &format!("cdt_loop_{}", start + i + 1));
        actual.next() == Some(full.as_str())
    })
}
pub fn capture(p: &Program, roots: usize) -> BTreeMap<String, String> {
    p.functions
        .iter()
        .filter(|f| {
            f.symbol
                .strip_prefix("fn_")
                .and_then(|id| id.parse::<usize>().ok())
                .is_some_and(|id| id < roots)
        })
        .filter_map(|f| Some((f.symbol.clone(), render(f)?.0)))
        .collect()
}
pub fn export(
    schedule: Result<crate::verification::schedules::Schedule, String>,
    before: &BTreeMap<String, String>,
    p: &Program,
    rust: &str,
) -> Result<String, String> {
    let mut lean = include_str!("../../../proofs/Generator.lean").to_owned();
    lean.push_str("\nnamespace Cdelta.Generator\n");
    let mut n = 0;
    for (i, f) in p.functions.iter().enumerate() {
        let Some(src) = before.get(&f.symbol) else {
            eprintln!("cdt: generator proof omitted {}", f.symbol);
            continue;
        };
        let (after, expected) = render(f).ok_or("optimized expression outside generator model")?;
        if !matches_rust(&expected, rust) {
            return Err(format!("Rust generator mismatch in {}", f.symbol));
        }
        writeln!(lean,"\n-- {}\ndef original{i} : Code Src := {src}\ndef optimized{i} : Code Src := {after}\nset_option maxRecDepth 8192 in\ntheorem translation{i} (ρ : Env) : observe (perform run 4096 (compile optimized{i})) ρ = observe (perform eval 4096 original{i}) ρ := by\n  rw [code_lowering]\n  rfl",f.symbol).unwrap();
        n += 1;
    }
    match schedule {
        Ok(before) => {
            if let Some(theorem) = before.lean(p)? {
                lean.push_str(&theorem);
                n += 1;
            }
        }
        Err(reason) => eprintln!("cdt: entry schedule omitted: {reason}"),
    }
    if n == 0 {
        return Err(
            "no eligible generator proof: use a scalar computation or isolated workers".into(),
        );
    }
    lean.push_str("end Cdelta.Generator\n");
    Ok(lean)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{backend::rust, cli::Runtime, semantics, syntax};
    #[test]
    fn rejects_changed_checked_operator_in_real_rust() {
        let text = "func add(n: int) -> int:\n\treturn n + 2\nfunc main() -> void:\n\treturn\n";
        let ast = syntax::parse(text, false, false, 0, &Default::default()).unwrap();
        let catalog = Default::default();
        let p = semantics::check(ast, &catalog, false).unwrap();
        let source = rust::emit(
            &p,
            false,
            Runtime::Hosted,
            [(0, "add.cdt".into(), text)],
            &catalog,
            false,
        )
        .source;
        let modified = source.replace("checked_add", "checked_sub");
        assert_ne!(modified, source);
        assert!(
            export(Err("unused".into()), &capture(&p, 1), &p, &modified)
                .unwrap_err()
                .contains("generator mismatch")
        );
    }
}
