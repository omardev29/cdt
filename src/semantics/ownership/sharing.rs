use crate::ir::{Expression, ExpressionKind as E, Statement, StatementKind as S, Type, UseMode};

use super::walk::{self, Modes};

/// An explicit immutable String binding keeps ownership. When both immutable
/// names need the value, share storage only if every other use is read-only.
pub(super) fn promote(body: &mut [Statement], modes: &Modes) {
    for index in 0..body.len() {
        let S::Bind {
            symbol: alias,
            value,
            mutable: false,
            shared: false,
            ..
        } = &body[index].kind
        else {
            continue;
        };
        let E::Load(owner) = &value.kind else {
            continue;
        };
        if value.ty != Type::String {
            continue;
        }
        let Some(source) = body[..index].iter().position(|statement| {
            matches!(
                &statement.kind, S::Bind { symbol, value, mutable: false, shared: false, .. }
                if symbol == owner && value.ty == Type::String && !matches!(value.kind, E::Load(_))
            )
        }) else {
            continue;
        };
        let mut read_after = false;
        let mut can_share = true;
        for (line, statement) in body
            .iter()
            .enumerate()
            .skip(source + 1)
            .filter(|(line, _)| *line != index)
        {
            walk::block(
                std::slice::from_ref(statement),
                modes,
                &mut |value, mode| {
                    if let E::Load(name) = &value.kind {
                        if name == owner && line > index {
                            read_after = true;
                        }
                        if matches!(mode, UseMode::Modify | UseMode::Consume)
                            && (name == owner || name == alias)
                        {
                            can_share = false;
                        }
                    }
                },
            );
        }
        if read_after && can_share {
            let S::Bind { shared, .. } = &mut body[source].kind else {
                unreachable!()
            };
            *shared = true;
            let S::Bind { value, shared, .. } = &mut body[index].kind else {
                unreachable!()
            };
            *shared = true;
            *value = Expression::new(
                value.position,
                Type::String,
                E::ShareText(Box::new(value.clone())),
            );
        }
    }
    for statement in body {
        match &mut statement.kind {
            S::If { arms, alternative } => {
                for (_, body) in arms {
                    promote(body, modes);
                }
                promote(alternative, modes);
            }
            S::For { body, .. } | S::While { body, .. } => promote(body, modes),
            S::Try(body, catches) => {
                promote(body, modes);
                for catch in catches {
                    promote(&mut catch.body, modes);
                }
            }
            S::Match(_, arms) => {
                for arm in arms {
                    promote(&mut arm.body, modes);
                }
            }
            _ => {}
        }
    }
}
