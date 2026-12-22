use std::collections::HashSet;

use crate::{
    diagnostics::Diagnostic,
    ir::Type,
    syntax::ast::{Program, Statement, StatementKind},
};

pub(super) fn extract(program: &mut Program) -> Result<(), Diagnostic> {
    for class in &mut program.classes {
        let mut occupied: HashSet<_> = class
            .fields
            .iter()
            .map(|field| field.name.clone())
            .collect();
        if occupied.len() != class.fields.len() {
            return Err(Diagnostic::new(class.position, "duplicate class field"));
        }
        if class.static_class {
            for field in std::mem::take(&mut class.fields) {
                if !(field.ty == Type::Bool || field.ty.number().is_some())
                    || field.getter.is_some()
                    || field.setter.is_some()
                {
                    return Err(Diagnostic::new(
                        field.position,
                        "static fields currently need a numeric or bool type and plain storage",
                    ));
                }
                let value = field.initial.ok_or_else(|| {
                    Diagnostic::new(field.position, "a static field needs an initializer")
                })?;
                let name = format!("{}.{}", class.name, field.name);
                if field.private {
                    program.private_static.insert(name.clone());
                } else if class.exported {
                    program.exported_values.insert(name.clone());
                }
                program.globals.push(Statement {
                    position: field.position,
                    kind: StatementKind::Bind {
                        name,
                        name_position: field.position,
                        declared: Some(field.ty),
                        mutable: true,
                        static_value: false,
                        value,
                    },
                });
            }
        }
        let mut instance = Vec::new();
        for method in std::mem::take(&mut class.methods) {
            if !method.static_method {
                instance.push(method);
                continue;
            }
            let mut function = method.function;
            if matches!(function.name.as_str(), "new" | "_init")
                || !occupied.insert(function.name.clone())
            {
                return Err(Diagnostic::new(
                    function.position,
                    "static method conflicts with a constructor or another member",
                ));
            }
            function.name = format!("{}.{}", class.name, function.name);
            if method.private {
                program.private_static.insert(function.name.clone());
            }
            function.exported = class.exported && !method.private;
            program.functions.push(function);
        }
        if let Some(method) = instance.iter().find(|method| {
            program
                .functions
                .iter()
                .any(|function| function.name == format!("{}.{}", class.name, method.function.name))
        }) {
            return Err(Diagnostic::new(
                method.function.position,
                "an instance method conflicts with a static method",
            ));
        }
        class.methods = instance;
    }
    Ok(())
}
