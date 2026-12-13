mod template;
use crate::{
    diagnostics::{Diagnostic, Position},
    ir::{Atom, Function, Type},
    syntax::ast::{self, Bound},
};

use super::Checker;

impl Checker<'_> {
    pub(super) fn resolve_type(&self, ty: Type, position: Position) -> Result<Type, Diagnostic> {
        substitute(
            ty,
            &self
                .substitutions
                .iter()
                .copied()
                .map(Some)
                .collect::<Vec<_>>(),
            position,
        )
    }

    pub(super) fn specialized_bodies(
        &mut self,
        functions: &[ast::Function],
        lowered: &mut Vec<Function>,
    ) -> Result<(), Diagnostic> {
        let mut cursor = 0;
        while let Some((id, types)) = self.pending.get(cursor).cloned() {
            self.substitutions = types;
            let name = format!("fn_{id}_g{cursor}");
            lowered.push(self.lower_function(&functions[id], name)?);
            self.substitutions.clear();
            cursor += 1;
        }
        Ok(())
    }

    pub(super) fn specialization(&mut self, id: usize, types: Vec<Type>) -> String {
        if types.is_empty() {
            return format!("fn_{id}");
        }
        let index = if let Some(index) = self
            .pending
            .iter()
            .position(|(other, args)| *other == id && args == &types)
        {
            index
        } else {
            let index = self.pending.len();
            self.pending.push((id, types));
            index
        };
        format!("fn_{id}_g{index}")
    }
}

pub(super) use template::check_templates;
pub(super) fn contains_parameter(ty: Type) -> bool {
    use Type::*;
    match ty {
        Generic(_) => true,
        Array(item) | Slice(item) | Fixed(item, _) | Option(item) | WritableSlice(item) => {
            matches!(item, Atom::Generic(_))
        }
        Dictionary(key, item) | Result(key, item) => {
            matches!(key, Atom::Generic(_)) || matches!(item, Atom::Generic(_))
        }
        _ => false,
    }
}

pub(super) fn substitute(
    ty: Type,
    bound: &[Option<Type>],
    position: Position,
) -> Result<Type, Diagnostic> {
    use Type::*;
    let atom = |item: Atom| {
        if let Atom::Generic(id) = item
            && let Some(Some(ty)) = bound.get(id)
        {
            ty.atom().filter(|atom| *atom != Atom::Void).ok_or_else(|| {
                Diagnostic::new(
                    position,
                    format!("{ty} cannot be used as an element or payload type here"),
                )
            })
        } else {
            Ok(item)
        }
    };
    Ok(match ty {
        Generic(id) => bound.get(id).copied().flatten().unwrap_or(ty),
        Array(item) => Array(atom(item)?),
        Slice(item) => Slice(atom(item)?),
        WritableSlice(item) => WritableSlice(atom(item)?),
        Fixed(item, len) => Fixed(atom(item)?, len),
        Option(item) => Option(atom(item)?),
        Dictionary(key, item) => Dictionary(atom(key)?, atom(item)?),
        Result(ok, err) => Result(atom(ok)?, atom(err)?),
        _ => ty,
    })
}

pub(super) fn unify(
    pattern: Type,
    ty: Type,
    bound: &mut [Option<Type>],
    position: Position,
) -> Result<(), Diagnostic> {
    use Type::*;
    match (pattern, ty) {
        (Generic(id), actual) if actual != Void => {
            if let Some(prev) = bound[id] {
                super::require_type(position, actual, prev)?;
            } else {
                bound[id] = Some(actual);
            }
        }
        (Array(a), Array(b)) | (Slice(a), Slice(b)) | (Option(a), Option(b)) => {
            unify(a.ty(), b.ty(), bound, position)?
        }
        (Fixed(a, n), Fixed(b, m)) if n == m => unify(a.ty(), b.ty(), bound, position)?,
        (Dictionary(a, x), Dictionary(b, y)) | (Result(a, x), Result(b, y)) => {
            unify(a.ty(), b.ty(), bound, position)?;
            unify(x.ty(), y.ty(), bound, position)?;
        }
        _ => super::require_type(position, ty, pattern)?,
    }
    Ok(())
}

pub(super) fn validate_requirements(
    function: &ast::Function,
    types: &[Type],
    position: Position,
) -> Result<(), Diagnostic> {
    for (parameter, ty) in function.generics.iter().zip(types) {
        for bound in &parameter.bounds {
            let satisfied = match bound {
                Bound::Numeric => ty.number().is_some(),
                Bound::Integral => ty.number().is_some_and(|number| !number.floating()),
                Bound::Equatable => ty.equatable(),
            };
            if !satisfied {
                return Err(Diagnostic::new(
                    position,
                    format!("{ty} does not meet {bound:?} for '{}'", parameter.name),
                )
                .with_note(parameter.position, "requirement declared here"));
            }
        }
    }
    Ok(())
}
