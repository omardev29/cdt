use std::collections::{HashMap, HashSet};

use crate::{
    diagnostics::{Diagnostic, Position},
    ir::{Operator, Type},
    syntax::ast::{
        Argument, Expression, ExpressionKind as E, Function, Program, Statement, StatementKind as S,
    },
};

const RESULT: &str = "#contract_result";

pub fn domains<'a>(
    functions: &[Function],
    maps: impl IntoIterator<Item = (usize, std::path::PathBuf, &'a str)>,
) -> Vec<serde_json::Value> {
    let files: Vec<_> = maps.into_iter().collect();
    functions
        .iter()
        .enumerate()
        .filter(|(_, function)| !function.contracts.is_empty())
        .map(|(id, function)| {
            let name = harness_name(&function.name, id);
            let assumptions: Vec<_> = function
                .contracts
                .iter()
                .filter(|contract| !contract.ensures)
                .filter_map(|contract| {
                    let at = contract.predicate.position;
                    let (offset, file, source) = files
                        .iter()
                        .rev()
                        .find(|(offset, _, _)| *offset < at.line)?;
                    let line = at.line - offset;
                    let condition = source.lines().nth(line - 1)?.trim();
                    Some(serde_json::json!({ "file": file, "line": line, "condition": condition }))
                })
                .collect();
            serde_json::json!({ "harness": name, "preconditions": assumptions })
        })
        .collect()
}

fn harness_name(name: &str, id: usize) -> String {
    let name: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    format!("contract_{name}_{id}")
}

pub struct Contract {
    pub name: String,
    pub assumptions: Vec<usize>,
}

pub fn prepare(
    program: &mut Program,
    enabled: bool,
) -> Result<HashMap<usize, Contract>, Diagnostic> {
    let functions = &mut program.functions;
    let supported = |ty| match ty {
        Type::Array(a) | Type::Fixed(a, _) => scalar(a.ty()),
        Type::Str | Type::String => true,
        Type::Class(id) => program.classes.iter().any(|c| {
            c.id == id
                && c.base.is_none()
                && !c.abstract_class
                && !c.fields.is_empty()
                && c.fields
                    .iter()
                    .all(|f| scalar(f.ty) && f.getter.is_none() && f.setter.is_none())
        }),
        _ => scalar(ty) || ty.number().is_some_and(|n| n.floating()),
    };
    let count = functions.len();
    let mut helpers = Vec::new();
    let mut harnesses = HashMap::new();
    for (id, function) in functions.iter_mut().enumerate() {
        if function.contracts.is_empty() {
            continue;
        }
        if !enabled {
            return Err(Diagnostic::new(
                function.contracts[0].predicate.position,
                "enable @requires and @ensures with --contracts",
            ));
        }
        if !function.generics.is_empty()
            || function
                .parameters
                .iter()
                .any(|parameter| parameter.variadic || !supported(parameter.ty))
            || !(function.result == Type::Void || supported(function.result))
        {
            return Err(Diagnostic::new(
                function.position,
                "contracts require int, bool, text, int/bool arrays or plain classes with stored int/bool fields",
            ));
        }
        if function
            .parameters
            .iter()
            .any(|parameter| parameter.name == "result")
        {
            return Err(Diagnostic::new(
                function.position,
                "'result' is reserved in a contracted function signature",
            ));
        }
        let parameters: HashSet<_> = function
            .parameters
            .iter()
            .map(|parameter| parameter.name.as_str())
            .collect();
        let snapshot: HashMap<_, _> = function
            .parameters
            .iter()
            .enumerate()
            .map(|(index, parameter)| (parameter.name.clone(), format!("#contract_arg_{index}")))
            .collect();
        let mut referenced = HashSet::new();
        let mut requires = Vec::new();
        let mut ensures = Vec::new();
        for contract in &function.contracts {
            pure(
                &contract.predicate,
                &parameters,
                contract.ensures && function.result != Type::Void,
            )?;
            if contract.ensures {
                let mut predicate = contract.predicate.clone();
                rename_names(&mut predicate, &snapshot, &mut referenced);
                ensures.push(predicate);
            } else {
                requires.push(contract.predicate.clone());
            }
        }
        let mut prefix = Vec::new();
        let mut assumptions = Vec::new();
        for (index, predicate) in requires.into_iter().enumerate() {
            let at = predicate.position;
            let name = format!("#requires_{id}_{index}");
            let helper_id = count + helpers.len();
            let arguments = function
                .parameters
                .iter()
                .map(|parameter| Argument {
                    name: None,
                    value: name_at(&parameter.name, at),
                })
                .collect();
            prefix.push(check(
                false,
                Expression {
                    position: at,
                    kind: E::Call(name.clone(), arguments, Vec::new()),
                },
            ));
            helpers.push(Function {
                contracts: Vec::new(),
                asynchronous: false,
                exported: false,
                member: None,
                aliases: Vec::new(),
                generics: Vec::new(),
                name,
                position: at,
                parameters: function.parameters.clone(),
                result: Type::Bool,
                body: vec![statement(at, S::Return(Some(predicate)))],
            });
            assumptions.push(helper_id);
        }
        if !ensures.is_empty() {
            for parameter in function
                .parameters
                .iter()
                .filter(|p| referenced.contains(&p.name))
            {
                prefix.push(statement(
                    function.position,
                    S::Bind {
                        name: snapshot[&parameter.name].clone(),
                        name_position: function.position,
                        declared: Some(parameter.ty),
                        mutable: false,
                        static_value: false,
                        value: {
                            let arg = name_at(&parameter.name, function.position);
                            if parameter.ty.owned() {
                                Expression {
                                    position: function.position,
                                    kind: E::Call(
                                        "#contract_snapshot".into(),
                                        vec![Argument {
                                            name: None,
                                            value: arg,
                                        }],
                                        vec![],
                                    ),
                                }
                            } else {
                                arg
                            }
                        },
                    },
                ));
            }
            returns(&mut function.body, &ensures, function.result);
            if function.result == Type::Void {
                function.body.extend(
                    ensures
                        .iter()
                        .cloned()
                        .map(|condition| check(true, condition)),
                );
            }
        }
        prefix.append(&mut function.body);
        function.body = prefix;

        let name = harness_name(&function.name, id);
        harnesses.insert(id, Contract { name, assumptions });
    }
    functions.extend(helpers);
    Ok(harnesses)
}

pub fn scalar(ty: Type) -> bool {
    matches!(ty, Type::INT | Type::Bool)
}

pub fn pure(
    value: &Expression,
    names: &HashSet<&str>,
    allow_result: bool,
) -> Result<(), Diagnostic> {
    match &value.kind {
        E::Name(name) if names.contains(name.as_str()) || (allow_result && name == "result") => {
            Ok(())
        }
        E::Integer(_) | E::Float(_) | E::Boolean(_) | E::Text(_) => Ok(()),
        E::TextView(owner)
        | E::Member(owner, _, None)
        | E::RangeMember(owner, crate::ir::RangeMember::Length) => pure(owner, names, allow_result),
        E::RangeIndex(owner, index) => {
            pure(owner, names, allow_result)?;
            pure(index, names, allow_result)
        }
        E::Unary(Operator::Not | Operator::Subtract | Operator::Add, value) => {
            pure(value, names, allow_result)
        }
        E::Binary(
            left,
            Operator::Add
            | Operator::Subtract
            | Operator::Divide
            | Operator::Remainder
            | Operator::Multiply
            | Operator::And
            | Operator::Or
            | Operator::Equal
            | Operator::NotEqual
            | Operator::Less
            | Operator::LessEqual
            | Operator::Greater
            | Operator::GreaterEqual,
            right,
        ) => {
            pure(left, names, allow_result)?;
            pure(right, names, allow_result)
        }
        _ => Err(Diagnostic::new(
            value.position,
            "a contract predicate uses only literals, length, indexing, fields, parameters, pure operations, and a valid 'result'",
        )),
    }
}

fn rename_names(
    value: &mut Expression,
    names: &HashMap<String, String>,
    referenced: &mut HashSet<String>,
) {
    match &mut value.kind {
        E::Name(name) => {
            if let Some(replacement) = names.get(name) {
                referenced.insert(name.clone());
                *name = replacement.clone();
            }
        }
        E::RangeIndex(left, right) | E::Binary(left, _, right) => {
            rename_names(left, names, referenced);
            rename_names(right, names, referenced);
        }
        E::TextView(value)
        | E::Unary(_, value)
        | E::Member(value, _, None)
        | E::RangeMember(value, _) => rename_names(value, names, referenced),
        _ => {}
    }
}

fn name_at(name: &str, position: Position) -> Expression {
    Expression {
        position,
        kind: E::Name(name.into()),
    }
}

fn statement(position: Position, kind: S) -> Statement {
    Statement { position, kind }
}

fn check(ensures: bool, value: Expression) -> Statement {
    let position = value.position;
    let name = if ensures {
        "#contract_ensures"
    } else {
        "#contract_requires"
    };
    statement(
        position,
        S::Discard(Expression {
            position,
            kind: E::Call(
                name.into(),
                vec![Argument { name: None, value }],
                Vec::new(),
            ),
        }),
    )
}

fn returns(body: &mut Vec<Statement>, ensures: &[Expression], result: Type) {
    let mut rewritten = Vec::with_capacity(body.len());
    for mut item in std::mem::take(body) {
        match &mut item.kind {
            S::Return(value) => {
                let name = format!("{RESULT}_{}_{}", item.position.line, item.position.column);
                if let Some(value) = value.take() {
                    rewritten.push(statement(
                        item.position,
                        S::Bind {
                            name: name.clone(),
                            name_position: item.position,
                            declared: Some(result),
                            static_value: false,
                            mutable: true,
                            value,
                        },
                    ));
                    item.kind = S::Return(Some(name_at(&name, item.position)));
                }
                let names = HashMap::from([("result".into(), name)]);
                rewritten.extend(ensures.iter().cloned().map(|mut predicate| {
                    rename_names(&mut predicate, &names, &mut HashSet::new());
                    check(true, predicate)
                }));
            }
            S::If { arms, alternative } => {
                for (_, body) in arms {
                    returns(body, ensures, result);
                }
                returns(alternative, ensures, result);
            }
            S::While { body, .. } | S::For { body, .. } => returns(body, ensures, result),
            S::Try(body, catches) => {
                returns(body, ensures, result);
                for catch in catches {
                    returns(&mut catch.body, ensures, result);
                }
            }
            S::Match(_, arms) => {
                for arm in arms {
                    returns(&mut arm.body, ensures, result);
                }
            }
            _ => {}
        }
        rewritten.push(item);
    }
    *body = rewritten;
}

// Name resolution can turn field syntax or class equality into method calls.
// Check purity again on resolved predicates, before adding proof assumptions.
pub fn check_resolved(value: &crate::ir::Expression) -> Result<(), Diagnostic> {
    use crate::ir::{Expression, ExpressionKind as E, Native};
    fn pure(value: &Expression) -> bool {
        match &value.kind {
            E::Load(_) | E::Literal(_) => true,
            E::Native(Native::NonEmpty, values, _) => values.iter().all(pure),
            E::TextView(x) | E::Unary(_, x) | E::Field(x, _) | E::RangeMember(x, _) => pure(x),
            E::Binary(x, _, y) | E::RangeIndex(x, y) => pure(x) && pure(y),
            _ => false,
        }
    }

    if pure(value) {
        Ok(())
    } else {
        Err(Diagnostic::new(
            value.position,
            "expected a pure contract predicate over local values, without implicit methods or accessors",
        ))
    }
}
