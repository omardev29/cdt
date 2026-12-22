use std::collections::BTreeSet;

use crate::{
    diagnostics::Diagnostic,
    ir::{
        Expression, ExpressionKind as E, Native, Operator, Program, Statement, StatementKind as S,
    },
};

use super::evaluate::{Facts, boolean, integer, record, value};

/// Check straight-line paths before optional optimization changes their shape.
pub(crate) fn overflow(program: &Program) -> Result<(), Diagnostic> {
    let external = super::externally_mutable(program);
    for statements in std::iter::once(program.globals.as_slice())
        .chain(
            program
                .functions
                .iter()
                .map(|function| function.body.as_slice()),
        )
        .chain(std::iter::once(program.body.as_slice()))
    {
        block(statements, &mut Facts::new(), &external)?;
    }
    Ok(())
}

fn block(
    body: &[Statement],
    facts: &mut Facts,
    external: &BTreeSet<String>,
) -> Result<bool, Diagnostic> {
    for statement in body {
        match &statement.kind {
            S::Bind { symbol, value, .. } | S::Assign { symbol, value } => {
                if !expression(value, facts)? {
                    return Ok(false);
                }
                if !external.contains(symbol) {
                    record(facts, symbol, value);
                }
            }
            S::Discard(item) => {
                if !expression(item, facts)? {
                    return Ok(false);
                }
            }
            S::Return(item) => {
                if let Some(item) = item {
                    expression(item, facts)?;
                }
                return Ok(false);
            }
            S::Throw(item) => {
                expression(item, facts)?;
                return Ok(false);
            }
            S::If { arms, alternative } => {
                let mut selected = alternative;
                for (condition, inner) in arms {
                    if !expression(condition, facts)? {
                        return Ok(false);
                    }
                    match boolean(condition, facts) {
                        Some(true) => {
                            selected = inner;
                            break;
                        }
                        Some(false) => {}
                        None => return Ok(false),
                    }
                }
                if !block(selected, facts, external)? {
                    return Ok(false);
                }
            }
            S::Declare { symbol, .. } => {
                facts.remove(symbol);
            }
            _ => return Ok(false),
        }
    }
    Ok(true)
}

fn expression(node: &Expression, facts: &Facts) -> Result<bool, Diagnostic> {
    use Operator::*;
    let overflow = || {
        Diagnostic::new(
            node.position,
            format!("integer overflow: result does not fit in {}", node.ty),
        )
        .with_help("use a wider type or a checked operation if overflow should be handled")
    };
    match &node.kind {
        E::Literal(_) | E::Load(_) => Ok(true),
        E::Unary(op, inner) => {
            if !expression(inner, facts)? {
                return Ok(false);
            }
            if *op == Subtract
                && let Some(number) = node.ty.number()
                && number.signed()
                && !number.floating()
                && integer(inner, facts) == Some(number.bounds().0)
            {
                return Err(overflow());
            }
            Ok(*op != Subtract
                || node.ty.number().is_some_and(|number| number.floating())
                || value(node, facts).is_some())
        }
        E::Binary(left, op, right) => {
            if !expression(left, facts)? {
                return Ok(false);
            }
            if matches!(op, And | Or | Nor) {
                match (op, boolean(left, facts)) {
                    (And, Some(false)) | (Or | Nor, Some(true)) => return Ok(true),
                    (_, None) => return Ok(false),
                    _ => {}
                }
            }
            if !expression(right, facts)? {
                return Ok(false);
            }
            if let Some(number) = node.ty.number().filter(|ty| !ty.floating()) {
                if let (Some(a), Some(b)) = (integer(left, facts), integer(right, facts)) {
                    let too_large = match op {
                        Add | Subtract | Multiply => value(node, facts).is_none(),
                        Divide => number.signed() && a == number.bounds().0 && b == -1,
                        Power if b >= 0 => value(node, facts).is_none(),
                        _ => false,
                    };
                    if too_large {
                        return Err(overflow());
                    }
                }
                return Ok(value(node, facts).is_some());
            }
            Ok(true)
        }
        E::Native(op, args, _) => {
            for arg in args {
                if !expression(arg, facts)? {
                    return Ok(false);
                }
            }
            if *op == Native::Abs
                && let Some(number) = node.ty.number().filter(|ty| ty.signed() && !ty.floating())
                && integer(&args[0], facts) == Some(number.bounds().0)
            {
                return Err(overflow());
            }
            Ok(false)
        }
        E::Call { evaluated, .. } => {
            for (_, argument) in evaluated {
                if !expression(argument, facts)? {
                    break;
                }
            }
            Ok(false)
        }
        E::Select { condition, yes, no } => {
            if !expression(condition, facts)? {
                return Ok(false);
            }
            match boolean(condition, facts) {
                Some(true) => expression(yes, facts),
                Some(false) => expression(no, facts),
                None => Ok(false),
            }
        }
        // Unmodeled expressions can fail or have observable effects. Do not
        // reject a later runtime operation on the assumption they succeed.
        _ => Ok(false),
    }
}
