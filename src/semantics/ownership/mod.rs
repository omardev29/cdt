mod flow;
mod sharing;
mod walk;

use std::collections::HashMap;

use crate::{
    diagnostics::Diagnostic,
    ir::{Function, Statement, Type, UseMode},
};

use flow::Origin;

pub(crate) fn visit(
    body: &[Statement],
    modes: &HashMap<String, Vec<UseMode>>,
    mut visitor: impl FnMut(&crate::ir::Expression),
) {
    walk::block(body, modes, &mut |expr, _| visitor(expr))
}

pub(super) fn check(
    functions: &mut [Function],
    globals: &[Statement],
    body: &mut [Statement],
) -> Result<(), Diagnostic> {
    let mut modes: HashMap<_, _> = functions
        .iter()
        .map(|function| (function.symbol.clone(), function.modes.clone()))
        .collect();
    loop {
        let mut changed = false;
        for function in functions.iter() {
            let parameters: HashMap<_, _> = function
                .parameters
                .iter()
                .enumerate()
                .filter(|(index, (_, ty))| {
                    ty.owned() || *index >= function.parameters.len() - function.captures
                })
                .map(|(index, (name, _))| (name.as_str(), index))
                .collect();
            let mut required = modes[&function.symbol].clone();
            walk::block(&function.body, &modes, &mut |value, mode| {
                if let crate::ir::ExpressionKind::Load(name) = &value.kind
                    && let Some(&index) = parameters.get(name.as_str())
                {
                    required[index] = required[index].max(mode);
                }
            });
            let current = modes.get_mut(&function.symbol).unwrap();
            changed |= *current != required;
            *current = required;
        }
        if !changed {
            break;
        }
    }
    for function in functions.iter_mut() {
        sharing::promote(&mut function.body, &modes);
    }
    sharing::promote(body, &modes);
    let mut returns = HashMap::new();
    loop {
        let mut changed = false;
        for function in functions
            .iter()
            .filter(|function| borrowed(function.result))
        {
            let input = flow::Input {
                modes: &modes,
                returns: &returns,
            };
            let inferred = flow::origins(function, input);
            let current = returns
                .entry(function.symbol.clone())
                .or_insert_with(Vec::new);
            for origin in inferred {
                if origin != Origin::Unknown && !current.contains(&origin) {
                    changed = true;
                    current.push(origin);
                }
            }
        }
        if !changed {
            break;
        }
    }
    let input = flow::Input {
        modes: &modes,
        returns: &returns,
    };
    for function in functions {
        function.modes = modes[&function.symbol].clone();
        let origins = flow::verify(Some(function), &function.body, input)?;
        if borrowed(function.result) {
            let mut argument = None;
            for origin in origins {
                match origin {
                    Origin::Static => {}
                    Origin::Parameter(index)
                        if !argument.is_some_and(|previous| previous != index) =>
                    {
                        argument = Some(index);
                    }
                    Origin::Parameter(_) => {
                        return Err(Diagnostic::new(
                            function.position,
                            "a returned view needs a single identifiable argument origin",
                        ));
                    }
                    Origin::Owner(_) => {
                        return Err(Diagnostic::new(
                            function.position,
                            "a view cannot outlive its local owner",
                        ));
                    }
                    Origin::Unknown => {
                        return Err(Diagnostic::new(
                            function.position,
                            "cannot determine the origin of the returned view",
                        ));
                    }
                }
            }
            if let Some(index) = argument {
                if function.variadic && index + 1 == function.parameters.len() {
                    return Err(Diagnostic::new(
                        function.position,
                        "a variadic slice cannot escape its call",
                    ));
                }
                if function.modes[index] == UseMode::Consume {
                    return Err(Diagnostic::new(
                        function.position,
                        "cannot return a view into a consumed parameter",
                    ));
                }
                function.return_origin = Some(index);
            }
        }
    }
    flow::verify(None, globals, input)?;
    flow::verify(None, body, input)?;
    Ok(())
}

pub(super) fn borrowed(ty: Type) -> bool {
    matches!(
        ty,
        Type::Str
            | Type::ClassRef(..)
            | Type::VariantView
            | Type::DictionaryIter(..)
            | Type::DictionaryItems(..)
            | Type::TextSplit
            | Type::Slice(_)
            | Type::WritableSlice(_)
            | Type::SplitPair(..)
            | Type::SplitResult(..)
    )
}

fn exclusive(ty: Type) -> bool {
    matches!(
        ty,
        Type::WritableSlice(_) | Type::SplitPair(_, true) | Type::SplitResult(_, true)
    )
}
