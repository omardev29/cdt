use crate::{
    diagnostics::{Diagnostic, Position},
    ir::{Expression, ExpressionKind as E, Operator, StatementKind, Type},
    syntax::ast::{self, Argument, ExpressionKind as A},
};

use super::{FieldInfo, declarations::constructing, specialized_symbol};
use crate::semantics::{Binding, Checker};

impl Checker<'_> {
    pub(in crate::semantics) fn class_receiver(&self, owner: &ast::Expression) -> bool {
        if let ast::ExpressionKind::Name(name) = &owner.kind
            && name == "self"
            && self.in_constructor()
        {
            return true;
        }
        let class = |ty| matches!(ty, Type::Class(_) | Type::ClassRef(..) | Type::Foreign(_));
        self.hint(owner).map_or_else(
            || {
                self.clone()
                    .expression(owner, None, false)
                    .is_ok_and(|value| class(value.ty))
            },
            class,
        )
    }

    pub(in crate::semantics) fn has_member(&self, name: &str) -> bool {
        self.member.as_ref().is_some_and(|(id, _)| {
            self.classes.field(*id, name).is_some() || self.classes.method(*id, name).is_some()
        })
    }

    pub(in crate::semantics) fn class_member(
        &mut self,
        owner: &ast::Expression,
        name: &str,
        args: Option<&[Argument]>,
        position: Position,
        guaranteed: bool,
    ) -> Result<Expression, Diagnostic> {
        if let A::Name(receiver) = &owner.kind {
            if receiver == "self" && self.in_constructor() {
                if args.is_some() {
                    return Err(Diagnostic::new(
                        position,
                        "an incomplete receiver cannot call a method",
                    ));
                }
                return self.constructor_slot(name, position);
            }
            if receiver == "super" {
                let current = self
                    .member
                    .as_ref()
                    .and_then(|(id, _)| self.classes.nodes[id].base)
                    .ok_or_else(|| {
                        Diagnostic::new(position, "super needs an inherited receiver")
                    })?;
                let receiver = self.class_self(position)?;
                return self.class_access(
                    receiver,
                    name,
                    args,
                    position,
                    guaranteed,
                    Some(current),
                );
            }
        }
        let receiver = self.expression(owner, None, guaranteed)?;
        if let Type::Foreign(id) = receiver.ty
            && let Some(args) = args
        {
            let signature = self.foreign.method(id, name).ok_or_else(|| {
                Diagnostic::new(
                    position,
                    format!("no supported public foreign method '{name}'"),
                )
            })?;
            return self.foreign_call(
                signature.clone(),
                Some(receiver),
                args,
                position,
                guaranteed,
            );
        }
        self.class_access(receiver, name, args, position, guaranteed, None)
    }

    pub(in crate::semantics) fn implicit_member(
        &mut self,
        name: &str,
        args: Option<&[Argument]>,
        position: Position,
        guaranteed: bool,
    ) -> Result<Expression, Diagnostic> {
        let owner = ast::Expression {
            position,
            kind: A::Name("self".into()),
        };
        self.class_member(&owner, name, args, position, guaranteed)
    }

    fn class_access(
        &mut self,
        receiver: Expression,
        name: &str,
        args: Option<&[Argument]>,
        at: Position,
        guaranteed: bool,
        base: Option<usize>,
    ) -> Result<Expression, Diagnostic> {
        if receiver.ty == Type::Range && args.is_none() {
            let member = match name {
                "start" => Some(crate::ir::RangeMember::Start),
                "stop" => Some(crate::ir::RangeMember::Stop),
                "step" => Some(crate::ir::RangeMember::Step),
                _ => None,
            };
            if let Some(member) = member {
                return Ok(Expression::new(
                    at,
                    Type::INT,
                    E::RangeMember(Box::new(receiver), member),
                ));
            }
        }
        let receiver = self.dereference(receiver, at)?;
        let Type::Class(id) = receiver.ty else {
            if let Type::ClassRef(base, true, false) = receiver.ty {
                return self.dynamic_access(base, receiver, name, args, at, guaranteed);
            }
            return Err(
                Diagnostic::new(at, format!("unknown member '{name}' on {}", receiver.ty)).suggest(
                    name,
                    ["start", "stop", "step", "count", "index", "view", "append"],
                ),
            );
        };
        let lookup = base.unwrap_or(id);
        if let Some(args) = args {
            let (declaring, method) = self.classes.method(lookup, name).ok_or_else(|| {
                Diagnostic::new(
                    at,
                    format!(
                        "unknown method '{name}' on {}",
                        self.classes.nodes[&id].name
                    ),
                )
            })?;
            self.check_private(declaring, method.private, name, at)?;
            if name == "_init" || method.abstract_method || (base.is_some() && name == "new") {
                return Err(Diagnostic::new(
                    at,
                    "this method cannot be called on a concrete receiver here",
                ));
            }
            let symbol = specialized_symbol(&method.symbol, declaring, id);
            return self.call_member(&symbol, receiver, args, at, guaranteed);
        }
        let (declaring, field) = self.field(lookup, name, at)?;
        let direct = self.backing(declaring, name, "get");
        if !direct && let Some(get) = &field.getter {
            return self.call_member(
                &specialized_symbol(get, declaring, id),
                receiver,
                &[],
                at,
                guaranteed,
            );
        }
        self.field_place(self.project(receiver, declaring), &field, at)
    }

    pub(in crate::semantics) fn assign_member(
        &mut self,
        owner: &ast::Expression,
        name: &str,
        compound: Option<Operator>,
        source: &ast::Expression,
        at: Position,
        guaranteed: bool,
    ) -> Result<StatementKind, Diagnostic> {
        let constructor =
            matches!(&owner.kind, A::Name(name) if name == "self") && self.in_constructor();
        let receiver = if constructor {
            None
        } else {
            let receiver = self.expression(owner, None, guaranteed)?;
            Some(self.dereference(receiver, at)?)
        };
        let (place, setter, ty) = if let Some(receiver) = receiver {
            let Type::Class(id) = receiver.ty else {
                return Err(Diagnostic::new(
                    at,
                    "field assignment requires a mutable class place",
                ));
            };
            if !stable_place(&receiver) {
                return Err(Diagnostic::new(
                    at,
                    "field assignment requires a stable class place",
                ));
            }
            let (declaring, field) = self.field(id, name, at)?;
            let ty = field.ty;
            if !self.backing(declaring, name, "set")
                && let Some(setter) = &field.setter
            {
                (
                    receiver,
                    Some(specialized_symbol(setter, declaring, id)),
                    ty,
                )
            } else {
                (
                    self.field_place(self.project(receiver, declaring), &field, at)?,
                    None,
                    ty,
                )
            }
        } else {
            let place = self.constructor_slot(name, at)?;
            let ty = place.ty;
            (place, None, ty)
        };
        let value = if let Some(op) = compound {
            self.class_compound(owner, name, op, source, ty, guaranteed)?
        } else {
            self.expect(source, ty, guaranteed)?
        };
        if let Some(setter) = setter {
            let temporary = self.symbol("property_value");
            let local = "#property_value".to_owned();
            self.scopes.push(Default::default());
            self.bind(
                &local,
                Binding {
                    declared: ty,
                    mutable: false,
                    symbol: temporary.clone(),
                    position: at,
                    constant: None,
                    global: false,
                    parameter: false,
                },
                at,
            )?;
            let call = self.call_member(
                &setter,
                place,
                &[Argument {
                    name: None,
                    value: ast::Expression {
                        position: at,
                        kind: A::Name(local),
                    },
                }],
                at,
                guaranteed,
            );
            self.end_scope();
            return Ok(StatementKind::Discard(Expression::new(
                at,
                Type::Void,
                E::Scoped {
                    temporary,
                    argument: Box::new(value),
                    body: Box::new(call?),
                },
            )));
        }
        if constructor && let E::Load(symbol) = place.kind {
            return Ok(StatementKind::Assign { symbol, value });
        }
        Ok(StatementKind::PutField(place, value))
    }

    fn class_compound(
        &mut self,
        owner: &ast::Expression,
        name: &str,
        op: Operator,
        source: &ast::Expression,
        ty: Type,
        guaranteed: bool,
    ) -> Result<Expression, Diagnostic> {
        let at = owner.position;
        self.expect(
            &ast::Expression {
                position: at,
                kind: A::Binary(
                    Box::new(ast::Expression {
                        position: at,
                        kind: A::Member(Box::new(owner.clone()), name.into(), None),
                    }),
                    op,
                    Box::new(source.clone()),
                ),
            },
            ty,
            guaranteed,
        )
    }

    fn constructor_slot(&self, name: &str, at: Position) -> Result<Expression, Diagnostic> {
        let id = self.member.as_ref().unwrap().0;
        let (declaring, field) = self.field(id, name, at)?;
        if id == declaring {
            if !field.stored {
                return Err(Diagnostic::new(
                    at,
                    "computed property has no backing field to initialize",
                ));
            }
            let binding = self
                .binding(&format!("#field_{}", field.slot), at)
                .map_err(|_| {
                    Diagnostic::new(at, format!("field '{name}' is not initialized yet"))
                })?;
            Ok(Expression::new(
                at,
                binding.declared,
                E::Load(binding.symbol),
            ))
        } else {
            let base = self.classes.nodes[&id].base.unwrap();
            let binding = self.binding("#field_base", at)?;
            let place = self.project(
                Expression::new(at, Type::Class(base), E::Load(binding.symbol)),
                declaring,
            );
            self.field_place(place, &field, at)
        }
    }

    pub(in crate::semantics) fn in_constructor(&self) -> bool {
        self.member
            .as_ref()
            .is_some_and(|(_, backing)| constructing(backing.as_deref()))
    }

    fn class_self(&self, position: Position) -> Result<Expression, Diagnostic> {
        let receiver = self.binding("self", position)?;
        Ok(Expression::new(
            position,
            receiver.declared,
            E::Load(receiver.symbol),
        ))
    }

    fn field(&self, id: usize, name: &str, at: Position) -> Result<(usize, FieldInfo), Diagnostic> {
        let (owner, field) = self.classes.field(id, name).ok_or_else(|| {
            Diagnostic::new(
                at,
                format!("unknown field '{name}' on {}", self.classes.nodes[&id].name),
            )
            .suggest(
                name,
                self.classes
                    .ancestors(id)
                    .flat_map(|id| self.classes.nodes[&id].fields.keys().map(String::as_str)),
            )
        })?;
        self.check_private(owner, field.private, name, at)?;
        Ok((owner, field.clone()))
    }

    fn field_place(
        &self,
        receiver: Expression,
        field: &FieldInfo,
        at: Position,
    ) -> Result<Expression, Diagnostic> {
        if !field.stored {
            return Err(Diagnostic::new(
                at,
                "computed property has no backing field",
            ));
        }
        Ok(Expression::new(
            at,
            field.ty,
            E::Field(Box::new(receiver), field.slot.clone()),
        ))
    }

    fn backing(&self, declaring: usize, field: &str, access: &str) -> bool {
        self.member.as_ref().is_some_and(|(id, backing)| {
            *id == declaring
                && backing.as_deref().and_then(|rule| rule.split_once(':')) == Some((access, field))
        })
    }

    pub(super) fn check_private(
        &self,
        owner: usize,
        private: bool,
        member: &str,
        at: Position,
    ) -> Result<(), Diagnostic> {
        if private && !self.member.as_ref().is_some_and(|(id, _)| *id == owner) {
            return Err(Diagnostic::new(at, format!("member '{member}' is private")));
        }
        Ok(())
    }

    pub(super) fn project(&self, mut source: Expression, target: usize) -> Expression {
        while let Type::Class(id) = source.ty {
            if id == target {
                break;
            }
            let base = self.classes.nodes[&id]
                .base
                .expect("checked base projection");
            source = Expression::new(
                source.position,
                Type::Class(base),
                E::Field(Box::new(source), "base".into()),
            );
        }
        source
    }
}

pub(super) fn stable_place(value: &Expression) -> bool {
    match &value.kind {
        E::Load(_) => true,
        E::Field(owner, _) => stable_place(owner),
        _ => false,
    }
}
