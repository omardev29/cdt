use std::{collections::BTreeMap, fmt::Write};

use crate::{
    diagnostics::Diagnostic,
    ir::{Operator as Op, Type},
    syntax::ast::{Expression, ExpressionKind as E, Program, StatementKind as S},
};

use super::contracts::{pure, scalar};

type Names = BTreeMap<String, String>;

pub fn export(program: &Program) -> Result<String, Diagnostic> {
    let mut lean = String::from(
        "import Lean\n\n-- C∆ 2027 scalar model for Lean 4.19.0.\n-- Theorems cover this model and its explicit domain assumptions.\n\nnamespace Cdelta\n\ndef InI64 (n : Int) : Prop := -9223372036854775808 ≤ n ∧ n ≤ 9223372036854775807\n\n",
    );
    let mut found = false;
    for (id, function) in program.functions.iter().enumerate() {
        if function.contracts.is_empty() {
            continue;
        }
        let unsupported = || {
            Diagnostic::new(
                function.position,
                "Lean export requires one pure return expression, concrete int/bool types, and at least one @ensures",
            )
        };
        let [statement] = function.body.as_slice() else {
            return Err(unsupported());
        };
        let S::Return(Some(body)) = &statement.kind else {
            return Err(unsupported());
        };
        if !scalar(function.result)
            || !function.generics.is_empty()
            || !function.contracts.iter().any(|contract| contract.ensures)
            || function
                .parameters
                .iter()
                .any(|parameter| parameter.variadic || !scalar(parameter.ty))
        {
            return Err(unsupported());
        }
        found = true;
        let base: String = function
            .name
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        let name = format!("cdt_{base}_{id}");
        let mut names = Names::new();
        let mut binders = Vec::new();
        let mut args = Vec::new();
        let mut assumptions = Vec::new();
        for (index, parameter) in function.parameters.iter().enumerate() {
            let name = format!("arg{index}");
            binders.push(format!("({name} : {})", sort(parameter.ty)));
            if parameter.ty == Type::INT {
                assumptions.push(format!("(h_input{index} : InI64 {name})"));
            }
            args.push(name.clone());
            names.insert(parameter.name.clone(), name);
        }
        let parameters = names.keys().map(String::as_str).collect();
        pure(body, &parameters, false)?;
        let mut bounds = Vec::new();
        let expression = translate(body, &names, &mut bounds)?;
        let binders = binders.join(" ");
        writeln!(
            lean,
            "def {name} {binders} : {} := {expression}\n",
            sort(function.result)
        )
        .unwrap();
        let call = format!("({name} {})", args.join(" "));
        let mut post_names = names.clone();
        post_names.insert("result".into(), call.clone());
        let mut goals = Vec::new();
        for (index, contract) in function.contracts.iter().enumerate() {
            let value = &contract.predicate;
            pure(value, &parameters, contract.ensures)?;
            let predicate = translate(
                value,
                if contract.ensures {
                    &post_names
                } else {
                    &names
                },
                &mut bounds,
            )?;
            if contract.ensures {
                goals.push(format!("({predicate} = true)"));
            } else {
                assumptions.push(format!("(h_requires{index} : {predicate} = true)"));
            }
        }
        if function.result == Type::INT {
            bounds.push(call);
        }
        for bound in bounds {
            goals.push(format!("InI64 ({bound})"));
        }
        writeln!(
            lean,
            "theorem {name}_contract {binders} {} : {} := by\n  simp [{name}, InI64] at * <;> omega\n",
            assumptions.join(" "),
            goals.join(" ∧ "),
        ).unwrap();
    }
    if !found {
        return Err(Diagnostic::new(
            program.position,
            "Lean export needs a contracted function",
        ));
    }
    lean.push_str("end Cdelta\n");
    Ok(lean)
}

fn sort(ty: Type) -> &'static str {
    if ty == Type::Bool { "Bool" } else { "Int" }
}

fn translate(
    value: &Expression,
    names: &Names,
    bounds: &mut Vec<String>,
) -> Result<String, Diagnostic> {
    let fail = || {
        Diagnostic::new(
            value.position,
            "Lean export supports linear integer arithmetic and Boolean predicates",
        )
    };
    let result = match &value.kind {
        E::Integer(value) => format!("({value} : Int)"),
        E::Boolean(value) => value.to_string(),
        E::Name(name) => names.get(name).cloned().ok_or_else(fail)?,
        E::Unary(op, value) => {
            let argument = translate(value, names, bounds)?;
            match op {
                Op::Not => format!("(!{argument})"),
                Op::Add => argument,
                Op::Subtract => {
                    let expression = format!("(-{argument})");
                    bounds.push(expression.clone());
                    expression
                }
                _ => return Err(fail()),
            }
        }
        E::Binary(left, op, right) => {
            let left = translate(left, names, bounds)?;
            let right = translate(right, names, bounds)?;
            match op {
                Op::Add | Op::Subtract => {
                    let operator = if *op == Op::Add { "+" } else { "-" };
                    let expression = format!("({left} {operator} {right})");
                    bounds.push(expression.clone());
                    expression
                }
                Op::And => format!("({left} && {right})"),
                Op::Or => format!("({left} || {right})"),
                _ => {
                    let operator = match op {
                        Op::Equal => "=",
                        Op::NotEqual => "≠",
                        Op::Less => "<",
                        Op::LessEqual => "≤",
                        Op::Greater => ">",
                        Op::GreaterEqual => "≥",
                        _ => return Err(fail()),
                    };
                    format!("(decide ({left} {operator} {right}))")
                }
            }
        }
        _ => return Err(fail()),
    };
    Ok(result)
}
