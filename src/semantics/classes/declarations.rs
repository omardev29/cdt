use std::collections::{BTreeMap, HashMap, HashSet};

use crate::{
    diagnostics::{Diagnostic, Position},
    ir::{self, Type},
    syntax::ast::{
        Accessor, Class, Expression, ExpressionKind as E, Function, Parameter, Statement,
        StatementKind as S,
    },
};

use super::{ClassInfo, Classes, FieldInfo, MethodInfo};

const CONSTRUCTING: &str = "#init";

impl Classes {
    pub(in crate::semantics) fn prepare(
        classes: &[Class],
        functions: &mut Vec<Function>,
    ) -> Result<Self, Diagnostic> {
        let names: HashMap<_, _> = classes
            .iter()
            .map(|class| (class.name.as_str(), class.id))
            .collect();
        let mut result = Self::default();
        for class in classes {
            let at = class.position;
            let base = class
                .base
                .as_deref()
                .map(|base| {
                    names
                        .get(base)
                        .copied()
                        .ok_or_else(|| Diagnostic::new(at, format!("unknown base class '{base}'")))
                })
                .transpose()?;
            let mut fields = BTreeMap::new();
            for field in &class.fields {
                if !storable(field.ty) {
                    return Err(Diagnostic::new(
                        field.position,
                        format!("{} cannot be stored in a class field", field.ty),
                    ));
                }
                let accessor = |access: &Option<Accessor>, kind: &str| {
                    access.as_ref().map(|access| match access {
                        Accessor::Inline(_) => {
                            format!("#class{}_{}_{}", class.id, kind, field.name)
                        }
                        Accessor::Linked(name) => method_symbol(class.id, name),
                    })
                };
                if fields
                    .insert(
                        field.name.clone(),
                        FieldInfo {
                            slot: format!("f_{}", field.name),
                            ty: field.ty,
                            private: field.private,
                            stored: field.initial.is_some()
                                || field.getter.is_none()
                                || field.setter.is_none(),
                            getter: accessor(&field.getter, "get"),
                            setter: accessor(&field.setter, "set"),
                        },
                    )
                    .is_some()
                {
                    return Err(Diagnostic::new(field.position, "duplicate class field"));
                }
            }
            let mut methods = BTreeMap::new();
            for method in &class.methods {
                let function = &method.function;
                if fields.contains_key(&function.name) || function.name == "new" {
                    return Err(Diagnostic::new(
                        function.position,
                        "method name conflicts with a class member",
                    ));
                }
                if method.abstract_method && (!class.abstract_class || method.private) {
                    return Err(Diagnostic::new(
                        function.position,
                        "abstract methods must be public in an abstract class",
                    ));
                }
                if function.name == "_init"
                    && (function.result != Type::Void
                        || method.overrides
                        || method.abstract_method
                        || method.private
                        || !function.generics.is_empty())
                {
                    return Err(Diagnostic::new(
                        function.position,
                        "_init must be a public, concrete, nongeneric method returning void",
                    ));
                }
                if methods
                    .insert(
                        function.name.clone(),
                        MethodInfo {
                            symbol: method_symbol(class.id, &function.name),
                            private: method.private,
                            abstract_method: method.abstract_method,
                            parameters: function.parameters.iter().map(|p| p.ty).collect(),
                            result: function.result,
                        },
                    )
                    .is_some()
                {
                    return Err(Diagnostic::new(function.position, "duplicate class method"));
                }
            }
            result.nodes.insert(
                class.id,
                ClassInfo {
                    name: class.name.clone(),
                    base,
                    fields,
                    methods,
                    position: at,
                    abstract_class: class.abstract_class,
                },
            );
        }
        for class in classes {
            let mut visited = HashSet::new();
            for id in result.ancestors(class.id) {
                if !visited.insert(id) {
                    return Err(Diagnostic::new(class.position, "cyclic class inheritance"));
                }
            }
        }
        for class in classes {
            result.validate(class)?;
            result.lower(class, functions)?;
        }
        let base_members: Vec<_> = functions
            .iter()
            .filter(|function| {
                function
                    .member
                    .as_ref()
                    .is_some_and(|(_, backing)| !constructing(backing.as_deref()))
            })
            .cloned()
            .collect();
        for function in base_members {
            let owner = function.member.as_ref().unwrap().0;
            for actual in result.concrete(owner).filter(|actual| *actual != owner) {
                let mut specialization = function.clone();
                specialization.name = super::specialized_symbol(&function.name, owner, actual);
                specialization.parameters[0].ty = Type::Class(actual);
                functions.push(specialization);
            }
        }
        // A body on an abstract receiver is instantiated for its concrete descendants.
        functions.retain(|function| {
            !function.member.as_ref().is_some_and(|(owner, backing)| {
                !constructing(backing.as_deref())
                    && function
                        .parameters
                        .first()
                        .is_some_and(|p| p.ty == Type::Class(*owner))
                    && result.nodes[owner].abstract_class
            })
        });
        result.dynamic_functions(classes, functions);
        Ok(result)
    }

    fn validate(&self, class: &Class) -> Result<(), Diagnostic> {
        let info = &self.nodes[&class.id];
        for field in &class.fields {
            if info.base.is_some_and(|base| {
                self.field(base, &field.name).is_some() || self.method(base, &field.name).is_some()
            }) {
                return Err(Diagnostic::new(
                    field.position,
                    "cannot redeclare an inherited member as a field",
                ));
            }
        }
        for method in &class.methods {
            let name = &method.function.name;
            if name == "_init" {
                continue;
            }
            let base = info
                .base
                .and_then(|id| self.method(id, name))
                .map(|(_, method)| method);
            if info.base.is_some_and(|id| self.field(id, name).is_some()) {
                return Err(Diagnostic::new(
                    method.function.position,
                    "cannot redeclare an inherited field as a method",
                ));
            }
            match base {
                Some(base)
                    if !base.private
                        && method.overrides
                        && !method.private
                        && info.methods[name].parameters == base.parameters
                        && method.function.result == base.result
                        && method.function.generics.is_empty() => {}
                Some(base) if base.private && !method.overrides => {}
                Some(_) => {
                    return Err(Diagnostic::new(
                        method.function.position,
                        "override must preserve the inherited public method signature",
                    ));
                }
                None if method.overrides => {
                    return Err(Diagnostic::new(
                        method.function.position,
                        "override has no base method",
                    ));
                }
                None => {}
            }
        }
        if !class.abstract_class {
            for id in self.ancestors(class.id) {
                for (name, method) in &self.nodes[&id].methods {
                    if method.abstract_method
                        && self
                            .method(class.id, name)
                            .is_some_and(|(_, resolved)| resolved.abstract_method)
                    {
                        return Err(Diagnostic::new(
                            class.position,
                            format!("concrete class must implement abstract method '{name}'"),
                        ));
                    }
                }
            }
        }
        Ok(())
    }

    fn lower(&self, class: &Class, functions: &mut Vec<Function>) -> Result<(), Diagnostic> {
        let id = class.id;
        let mut linked = HashMap::new();
        for field in &class.fields {
            for (getter, accessor) in [(true, &field.getter), (false, &field.setter)] {
                match accessor {
                    Some(Accessor::Inline(function)) => {
                        let info = &self.nodes[&id].fields[&field.name];
                        let symbol = (if getter { &info.getter } else { &info.setter })
                            .as_ref()
                            .unwrap();
                        functions.push(member(
                            function.clone(),
                            id,
                            symbol.clone(),
                            Some(format!(
                                "{}:{}",
                                if getter { "get" } else { "set" },
                                field.name
                            )),
                        ));
                    }
                    Some(Accessor::Linked(name)) => {
                        let Some(method) = class
                            .methods
                            .iter()
                            .find(|method| &method.function.name == name)
                        else {
                            return Err(Diagnostic::new(
                                field.position,
                                format!("unknown linked accessor '{name}'"),
                            ));
                        };
                        let signature = &method.function;
                        let valid = if getter {
                            signature.parameters.is_empty() && signature.result == field.ty
                        } else {
                            signature.parameters.len() == 1
                                && signature.parameters[0].ty == field.ty
                                && signature.result == Type::Void
                        };
                        if !valid
                            || method.abstract_method
                            || !signature.generics.is_empty()
                            || signature.parameters.iter().any(|param| param.variadic)
                        {
                            return Err(Diagnostic::new(
                                field.position,
                                "invalid linked accessor signature",
                            ));
                        }
                        if linked
                            .insert(
                                name.clone(),
                                format!("{}:{}", if getter { "get" } else { "set" }, field.name),
                            )
                            .is_some()
                        {
                            return Err(Diagnostic::new(
                                field.position,
                                "a method may back only one property access",
                            ));
                        }
                    }
                    _ => {}
                }
            }
        }
        for method in &class.methods {
            let function = &method.function;
            if function.name != "_init" && !method.abstract_method {
                functions.push(member(
                    function.clone(),
                    id,
                    method_symbol(id, &function.name),
                    linked.remove(&function.name),
                ));
            }
        }
        functions.push(self.constructor(class)?);
        Ok(())
    }

    fn constructor(&self, class: &Class) -> Result<Function, Diagnostic> {
        let at = class.position;
        let info = &self.nodes[&class.id];
        let init = class
            .methods
            .iter()
            .find(|method| method.function.name == "_init");
        let mut body = init.map_or_else(Vec::new, |init| init.function.body.clone());
        let mut prefix = Vec::new();
        let mut assembly = Vec::new();
        if let Some(base) = info.base {
            let function = format!("#class{base}_new");
            let explicit = body.first().and_then(base_arguments).cloned();
            if explicit.is_some() {
                body.remove(0);
            }
            prefix.push(init_field(
                at,
                "base",
                Type::Class(base),
                Some(Expression {
                    position: at,
                    kind: E::Call(function, explicit.unwrap_or_default(), Vec::new()),
                }),
            ));
            assembly.push(("base".into(), name(at, "#field_base".into())));
        }
        for field in &class.fields {
            let slot = &info.fields[&field.name];
            if !slot.stored {
                continue;
            }
            if init.is_none() && field.initial.is_none() {
                return Err(Diagnostic::new(
                    field.position,
                    "field needs an initializer or an explicit _init",
                ));
            }
            prefix.push(init_field(
                field.position,
                &slot.slot,
                field.ty,
                field.initial.clone(),
            ));
            assembly.push((
                slot.slot.clone(),
                name(field.position, format!("#field_{}", slot.slot)),
            ));
        }
        if needs_identity_byte(info) {
            let zero = Expression {
                position: at,
                kind: E::Integer(0),
            };
            prefix.push(init_field(
                at,
                "identity",
                Type::Number(ir::Number::U8),
                Some(zero),
            ));
            assembly.push(("identity".into(), name(at, "#field_identity".into())));
        }
        let value = Expression {
            position: at,
            kind: E::Assemble(class.id, assembly),
        };
        constructor_returns(&mut body, &value)?;
        prefix.append(&mut body);
        prefix.push(Statement {
            position: at,
            kind: S::Return(Some(value)),
        });
        Ok(Function {
            contracts: Vec::new(),
            asynchronous: false,
            exported: false,
            member: Some((class.id, Some(CONSTRUCTING.into()))),
            aliases: if class.abstract_class {
                Vec::new()
            } else {
                vec![format!("{}.new", class.name)]
            },
            name: format!("#class{}_new", class.id),
            position: at,
            parameters: init.map_or_else(Vec::new, |init| init.function.parameters.clone()),
            generics: Vec::new(),
            result: Type::Class(class.id),
            body: prefix,
        })
    }

    pub(in crate::semantics) fn check_contracts(
        &self,
        sources: &[Function],
        functions: &[ir::Function],
    ) -> Result<(), Diagnostic> {
        let implementations: HashMap<_, _> =
            functions.iter().map(|f| (f.symbol.as_str(), f)).collect();
        let checked = |source: &str| {
            let index = sources.iter().position(|f| f.name == source)?;
            implementations.get(format!("fn_{index}").as_str()).copied()
        };
        for (&id, info) in &self.nodes {
            for (name, method) in &info.methods {
                let Some(function) = checked(&method.symbol) else {
                    continue;
                };
                if name == "equals"
                    && method.result == Type::Bool
                    && method.parameters == [Type::Class(id)]
                    && (!function.errors.is_empty()
                        || function.modes.iter().any(|mode| *mode != ir::UseMode::Read))
                {
                    return Err(Diagnostic::new(
                        function.position,
                        "equals must be read-only and cannot propagate errors",
                    ));
                }
                if let Some((_, inherited)) = info.base.and_then(|base| self.method(base, name))
                    && !inherited.private
                    && name != "_init"
                    && let Some(base) = checked(&inherited.symbol)
                    && (function.errors.iter().any(|ty| !base.errors.contains(ty))
                        || function
                            .modes
                            .iter()
                            .zip(&base.modes)
                            .any(|(actual, allowed)| actual > allowed))
                {
                    return Err(Diagnostic::new(
                        function.position,
                        "override exceeds the base ownership or error contract",
                    )
                    .with_note(base.position, "base contract inferred here"));
                }
            }
        }
        Ok(())
    }

    pub(in crate::semantics) fn ir(&self) -> Vec<ir::Class> {
        self.nodes
            .iter()
            .map(|(&id, class)| {
                let mut fields: Vec<_> = class
                    .base
                    .into_iter()
                    .map(|base| ("base".into(), Type::Class(base)))
                    .chain(
                        class
                            .fields
                            .values()
                            .filter(|f| f.stored)
                            .map(|f| (f.slot.clone(), f.ty)),
                    )
                    .collect();
                if needs_identity_byte(class) {
                    fields.push(("identity".into(), Type::Number(ir::Number::U8)));
                }
                ir::Class {
                    id,
                    fields,
                    concrete: self.concrete(id).collect(),
                }
            })
            .collect()
    }
}

fn member(mut function: Function, id: usize, symbol: String, backing: Option<String>) -> Function {
    function.name = symbol;
    function.member = Some((id, backing));
    function.parameters.insert(
        0,
        Parameter {
            name: "self".into(),
            position: function.position,
            ty: Type::Class(id),
            default: None,
            variadic: false,
        },
    );
    function
}

fn method_symbol(id: usize, name: &str) -> String {
    format!("#class{id}_method_{name}")
}

fn init_field(position: Position, slot: &str, ty: Type, initial: Option<Expression>) -> Statement {
    let name = format!("#field_{slot}");
    let kind = if let Some(value) = initial {
        S::Bind {
            name,
            name_position: position,
            declared: Some(ty),
            mutable: true,
            static_value: false,
            value,
        }
    } else {
        S::Declare(name, ty)
    };
    Statement { position, kind }
}

fn name(position: Position, name: String) -> Expression {
    Expression {
        position,
        kind: E::Name(name),
    }
}

fn base_arguments(statement: &Statement) -> Option<&Vec<crate::syntax::ast::Argument>> {
    if let S::Discard(Expression {
        kind: E::Member(owner, member, Some(arguments)),
        ..
    }) = &statement.kind
        && matches!(&owner.kind, E::Name(name) if name == "super")
        && member == "_init"
    {
        Some(arguments)
    } else {
        None
    }
}

fn constructor_returns(body: &mut [Statement], value: &Expression) -> Result<(), Diagnostic> {
    for statement in body {
        if base_arguments(statement).is_some() {
            return Err(Diagnostic::new(
                statement.position,
                "super._init must be the first constructor statement",
            ));
        }
        match &mut statement.kind {
            S::Return(result) => {
                if result.is_some() {
                    return Err(Diagnostic::new(
                        statement.position,
                        "_init cannot return a value",
                    ));
                }
                *result = Some(value.clone());
            }
            S::If { arms, alternative } => {
                for (_, arm) in arms {
                    constructor_returns(arm, value)?;
                }
                constructor_returns(alternative, value)?;
            }
            S::For { body, .. } | S::While { body, .. } => constructor_returns(body, value)?,
            S::Match(_, arms) => {
                for arm in arms {
                    constructor_returns(&mut arm.body, value)?;
                }
            }
            S::Try(body, catches) => {
                constructor_returns(body, value)?;
                for catch in catches {
                    constructor_returns(&mut catch.body, value)?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn storable(ty: Type) -> bool {
    !matches!(
        ty,
        Type::Void | Type::ClassRef(..) | Type::Slice(..) | Type::WritableSlice(..)
    )
}

pub(super) fn constructing(backing: Option<&str>) -> bool {
    backing == Some(CONSTRUCTING)
}

fn needs_identity_byte(class: &ClassInfo) -> bool {
    class.base.is_none()
        && class
            .fields
            .values()
            .filter(|field| field.stored)
            .all(|field| matches!(field.ty, Type::Fixed(_, 0)))
}
