use std::collections::BTreeSet;

use crate::{
    ir::Type,
    syntax::ast::{
        Argument, Class, Expression, ExpressionKind as E, Function, Parameter, Statement,
        StatementKind as S,
    },
};

use super::Classes;

impl Classes {
    pub(super) fn concrete(&self, base: usize) -> impl Iterator<Item = usize> + '_ {
        self.nodes.iter().filter_map(move |(&id, class)| {
            (!class.abstract_class && self.ancestors(id).any(|ancestor| ancestor == base))
                .then_some(id)
        })
    }

    pub(super) fn dynamic_functions(&self, classes: &[Class], functions: &mut Vec<Function>) {
        for &base in self.nodes.keys() {
            let at = self.nodes[&base].position;
            let names: BTreeSet<_> = self
                .ancestors(base)
                .flat_map(|id| self.nodes[&id].methods.keys())
                .collect();
            for name in names {
                if name == "_init" {
                    continue;
                }
                let (owner, method) = self.method(base, name).unwrap();
                let signature = &classes
                    .iter()
                    .find(|class| class.id == owner)
                    .unwrap()
                    .methods
                    .iter()
                    .find(|method| &method.function.name == name)
                    .unwrap()
                    .function;
                if method.private
                    || !signature.generics.is_empty()
                    || signature.parameters.iter().any(|p| p.variadic)
                {
                    continue;
                }
                let holder = || Expression {
                    position: at,
                    kind: E::Name("#dynamic".into()),
                };
                let params = signature.parameters.clone();
                let arguments: Vec<_> = params
                    .iter()
                    .map(|param| Argument {
                        name: None,
                        value: Expression {
                            position: at,
                            kind: E::Name(param.name.clone()),
                        },
                    })
                    .collect();
                let mut arms = Vec::new();
                for actual in self.concrete(base) {
                    let receiver = Expression {
                        position: at,
                        kind: E::DynReceiver(Box::new(holder()), actual),
                    };
                    let call = Expression {
                        position: at,
                        kind: E::Member(Box::new(receiver), name.clone(), Some(arguments.clone())),
                    };
                    let body = if signature.result == Type::Void {
                        vec![
                            Statement {
                                position: at,
                                kind: S::Discard(call),
                            },
                            Statement {
                                position: at,
                                kind: S::Return(None),
                            },
                        ]
                    } else {
                        vec![Statement {
                            position: at,
                            kind: S::Return(Some(call)),
                        }]
                    };
                    arms.push((
                        Expression {
                            position: at,
                            kind: E::DynIs(Box::new(holder()), actual),
                        },
                        body,
                    ));
                }
                let Some((_, last)) = arms.pop() else {
                    continue;
                };
                let body = if arms.is_empty() {
                    last
                } else {
                    vec![Statement {
                        position: at,
                        kind: S::If {
                            arms,
                            alternative: last,
                        },
                    }]
                };
                let mut parameters = vec![Parameter {
                    name: "#dynamic".into(),
                    position: at,
                    ty: Type::ClassRef(base, true, false),
                    default: None,
                    variadic: false,
                }];
                parameters.extend(params);
                functions.push(Function {
                    contracts: Vec::new(),
                    asynchronous: false,
                    exported: false,
                    member: None,
                    aliases: Vec::new(),
                    name: format!("#dyn{base}_{name}"),
                    position: at,
                    parameters,
                    generics: Vec::new(),
                    result: signature.result,
                    body,
                });
            }
        }
    }
}
