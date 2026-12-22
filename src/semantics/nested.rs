use crate::{
    diagnostics::Diagnostic,
    ir::{Expression, ExpressionKind, UseMode},
    packages::link::tree::free_names,
    syntax::ast,
};

use super::{Binding, Checker, functions::CallSite};

#[derive(Clone)]
pub(super) struct Local {
    pub(super) function: ast::Function,
    pub(super) depth: usize,
    id: usize,
    captures: Vec<Binding>,
}

impl Checker<'_> {
    pub(super) fn declare_nested(&mut self, function: &ast::Function) -> Result<(), Diagnostic> {
        if function.asynchronous
            || !function.generics.is_empty()
            || function
                .parameters
                .iter()
                .any(|parameter| parameter.variadic)
        {
            return Err(Diagnostic::new(
                function.position,
                "nested functions currently support synchronous, non-generic, fixed signatures",
            ));
        }
        let depth = self.scopes.len();
        if self
            .nested
            .iter()
            .any(|local| local.depth == depth && local.function.name == function.name)
            || self.scopes.last().unwrap().contains_key(&function.name)
        {
            return Err(Diagnostic::new(
                function.position,
                "duplicate local declaration",
            ));
        }
        let (values, calls) = free_names(function);
        let mut captures: Vec<_> = values
            .into_iter()
            .filter_map(|name| self.lookup(&name))
            .filter(|binding| !binding.global && binding.constant.is_none())
            .cloned()
            .collect();
        for name in calls {
            if let Some(local) = self
                .nested
                .iter()
                .rev()
                .find(|local| local.function.name == name)
            {
                captures.extend(local.captures.iter().cloned());
            }
        }
        captures.sort_by(|a, b| a.symbol.cmp(&b.symbol));
        captures.dedup_by(|a, b| a.symbol == b.symbol);
        let id = usize::MAX - self.next_symbol;
        self.next_symbol += 1;
        self.nested.push(Local {
            function: function.clone(),
            depth,
            id,
            captures: captures.clone(),
        });
        let symbol = self.specialization(id, Vec::new());
        let mut child = self.clone();
        child.loops = 0;
        child.entry = false;
        let mut lowered = child.lower_function(function, symbol)?;
        self.next_symbol = child.next_symbol;
        self.pending = child.pending;
        self.dynamic_calls = child.dynamic_calls;
        lowered.captures = captures.len();
        for binding in captures {
            let modified = binding.mutable && assigned(&lowered.body, &binding.symbol);
            lowered.parameters.push((binding.symbol, binding.declared));
            lowered.modes.push(if modified {
                UseMode::Modify
            } else {
                UseMode::Read
            });
        }
        self.nested_bodies.borrow_mut().push(lowered);
        Ok(())
    }

    pub(super) fn call_nested(
        &mut self,
        local: &Local,
        arguments: &[ast::Argument],
        site: CallSite<'_>,
    ) -> Result<Expression, Diagnostic> {
        let position = site.position;
        let (_, mut expression) = self.candidate(local.id, &local.function, arguments, site)?;
        let ExpressionKind::Call {
            fixed, evaluated, ..
        } = &mut expression.kind
        else {
            unreachable!("nested calls use the ordinary call representation");
        };
        for capture in &local.captures {
            let temporary = self.symbol("capture");
            evaluated.push((
                temporary.clone(),
                Expression::new(
                    position,
                    capture.declared,
                    ExpressionKind::Load(capture.symbol.clone()),
                ),
            ));
            fixed.push(Expression::new(
                position,
                capture.declared,
                ExpressionKind::Load(temporary),
            ));
        }
        Ok(expression)
    }
}

fn assigned(body: &[crate::ir::Statement], symbol: &str) -> bool {
    use crate::ir::StatementKind as S;
    body.iter().any(|statement| match &statement.kind {
        S::Assign { symbol: target, .. } => target == symbol,
        S::If { arms, alternative } => {
            arms.iter().any(|(_, body)| assigned(body, symbol)) || assigned(alternative, symbol)
        }
        S::For { body, .. } | S::While { body, .. } => assigned(body, symbol),
        S::Try(body, catches) => {
            assigned(body, symbol) || catches.iter().any(|catch| assigned(&catch.body, symbol))
        }
        S::Match(_, arms) => arms.iter().any(|arm| assigned(&arm.body, symbol)),
        _ => false,
    })
}
