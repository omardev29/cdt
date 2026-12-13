use crate::{
    diagnostics::{Diagnostic, Position},
    ir::{Expression, ExpressionKind as E, Operator, Type},
    syntax::ast::{
        Argument, Expression as Ast, ExpressionKind as A, Statement, StatementKind as S,
    },
};

use super::members::stable_place;
use crate::semantics::Checker;

impl Checker<'_> {
    pub(in crate::semantics) fn null_literal(
        &self,
        context: Option<Type>,
        at: Position,
    ) -> Result<Expression, Diagnostic> {
        if let Some(ty @ Type::ClassRef(_, _, true)) = context {
            Ok(Expression::new(at, ty, E::Null))
        } else {
            Err(Diagnostic::new(
                at,
                "null requires a nullable class reference",
            ))
        }
    }

    pub(in crate::semantics) fn reference_conversion(
        &self,
        source: Expression,
        expected: Type,
    ) -> Result<Expression, Diagnostic> {
        let Type::ClassRef(base, dynamic, nullable) = expected else {
            return Ok(source);
        };
        let (source_position, ty) = (source.position, source.ty);
        if ty == Type::ClassRef(base, dynamic, false) && nullable {
            return Ok(Expression::new(
                source_position,
                expected,
                E::Construct(crate::ir::Tag::Some, Some(Box::new(source))),
            ));
        }
        let Type::Class(id) = ty else {
            return Ok(source);
        };
        if !self.classes.ancestors(id).any(|ancestor| ancestor == base) {
            return Ok(source);
        }
        if !dynamic && self.classes.nodes[&base].abstract_class {
            return Err(Diagnostic::new(
                source_position,
                "use Ref[Dyn[...]] to borrow an abstract class",
            ));
        }
        if !stable_place(&source) {
            return Err(Diagnostic::new(
                source_position,
                "a class reference requires a named owner or field",
            ));
        }
        let source = if dynamic {
            source
        } else {
            self.project(source, base)
        };
        Ok(Expression::new(
            source_position,
            expected,
            E::BorrowClass(Box::new(source)),
        ))
    }

    pub(in crate::semantics) fn dereference(
        &self,
        receiver: Expression,
        at: Position,
    ) -> Result<Expression, Diagnostic> {
        let Type::ClassRef(id, dynamic, nullable) = receiver.ty else {
            return Ok(receiver);
        };
        let receiver = if nullable {
            if !matches!(&receiver.kind, E::Load(name) if self.present_refs.contains(name)) {
                return Err(Diagnostic::new(
                    at,
                    "check this nullable class reference before accessing it",
                ));
            }
            Expression::new(
                at,
                Type::ClassRef(id, dynamic, false),
                E::RefValue(Box::new(receiver)),
            )
        } else {
            receiver
        };
        if dynamic {
            return Ok(receiver);
        }
        Ok(Expression::new(
            at,
            Type::Class(id),
            E::RefValue(Box::new(receiver)),
        ))
    }

    pub(in crate::semantics) fn null_comparison(
        &mut self,
        left: &Ast,
        op: Operator,
        right: &Ast,
        guaranteed: bool,
    ) -> Option<Result<Expression, Diagnostic>> {
        let reference = match (&left.kind, &right.kind) {
            (A::Null, A::Null) => {
                return Some(Err(Diagnostic::new(
                    left.position,
                    "null needs a type to compare",
                )));
            }
            (A::Null, _) => right,
            (_, A::Null) => left,
            _ => return None,
        };
        Some((|| {
            let at = reference.position;
            let value = self.expression(reference, None, guaranteed)?;
            if !matches!(value.ty, Type::ClassRef(_, _, true))
                || !matches!(op, Operator::Equal | Operator::NotEqual)
            {
                return Err(Diagnostic::new(
                    at,
                    "null can only be compared for equality with a nullable class reference",
                ));
            }
            let present = Expression::new(at, Type::Bool, E::RefPresent(Box::new(value)));
            if op == Operator::Equal {
                Ok(Expression::new(
                    at,
                    Type::Bool,
                    E::Unary(Operator::Not, Box::new(present)),
                ))
            } else {
                Ok(present)
            }
        })())
    }

    pub(in crate::semantics) fn invalidate_loop_refs(&mut self, body: &[Statement]) {
        for statement in body {
            match &statement.kind {
                S::Assign { name, .. } => {
                    if let Some(symbol) = self.lookup(name).map(|binding| binding.symbol.clone()) {
                        self.present_refs.remove(&symbol);
                    }
                }
                S::If { arms, alternative } => {
                    for (_, body) in arms {
                        self.invalidate_loop_refs(body);
                    }
                    self.invalidate_loop_refs(alternative);
                }
                S::For { body, .. } | S::While { body, .. } => self.invalidate_loop_refs(body),
                S::Match(_, arms) => {
                    for arm in arms {
                        self.invalidate_loop_refs(&arm.body);
                    }
                }
                S::Try(body, catches) => {
                    self.invalidate_loop_refs(body);
                    for catch in catches {
                        self.invalidate_loop_refs(&catch.body);
                    }
                }
                _ => {}
            }
        }
    }

    pub(in crate::semantics) fn mark_present(&mut self, condition: &Ast, truth: bool) {
        if let A::Binary(left, Operator::And, right) = &condition.kind
            && truth
        {
            self.mark_present(left, true);
            self.mark_present(right, true);
        }
        if let A::Binary(left, op, right) = &condition.kind
            && matches!(
                (op, truth),
                (Operator::NotEqual, true) | (Operator::Equal, false)
            )
        {
            let name = match (&left.kind, &right.kind) {
                (A::Null, A::Name(name)) | (A::Name(name), A::Null) => name,
                _ => return,
            };
            if let Some(binding) = self.lookup(name) {
                self.present_refs.insert(binding.symbol.clone());
            }
        }
    }

    pub(in crate::semantics) fn same_ref(
        &mut self,
        arguments: &[Argument],
        at: Position,
        guaranteed: bool,
    ) -> Result<Expression, Diagnostic> {
        let [left, right] = arguments else {
            return Err(Diagnostic::new(at, "same_ref takes two class references"));
        };
        if left.name.is_some() || right.name.is_some() {
            return Err(Diagnostic::new(at, "same_ref takes positional arguments"));
        }
        let left = self.expression(&left.value, None, guaranteed)?;
        let Type::ClassRef(_, _, _) = left.ty else {
            return Err(Diagnostic::new(at, "same_ref takes two class references"));
        };
        let right = self.expect(&right.value, left.ty, guaranteed)?;
        Ok(Expression::new(
            at,
            Type::Bool,
            E::SameRef(Box::new(left), Box::new(right)),
        ))
    }

    pub(super) fn dynamic_access(
        &mut self,
        base: usize,
        receiver: Expression,
        name: &str,
        args: Option<&[Argument]>,
        at: Position,
        guaranteed: bool,
    ) -> Result<Expression, Diagnostic> {
        let (owner, method) = self
            .classes
            .method(base, name)
            .ok_or_else(|| Diagnostic::new(at, format!("unknown dynamic method '{name}'")))?;
        self.check_private(owner, method.private, name, at)?;
        let args = args.ok_or_else(|| Diagnostic::new(at, "expected a dynamic method call"))?;
        let symbol = format!("#dyn{base}_{name}");
        let result = self.call_member(&symbol, receiver, args, at, guaranteed)?;
        self.dynamic_calls.insert(symbol);
        Ok(result)
    }
}
