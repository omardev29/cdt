use crate::ir::{Program, StatementKind, Type, UseMode};

use super::Emitter;

impl Emitter<'_> {
    pub(super) fn functions(&mut self, program: &Program) {
        for statement in &program.globals {
            if let StatementKind::Bind {
                symbol,
                global: true,
                value,
                ..
            } = &statement.kind
            {
                let storage = self.rust_type(value.ty).replace('&', "&'static ");
                let storage = if self.mutable_globals.contains(symbol) {
                    format!("std::sync::Mutex<{storage}>")
                } else {
                    storage
                };
                self.line(0, format_args!("static g_{symbol}: std::sync::OnceLock<{storage}> = std::sync::OnceLock::new();"));
            }
        }
        for function in &program.functions {
            let parameters = function
                .parameters
                .iter()
                .zip(&function.modes)
                .enumerate()
                .map(|(index, ((name, ty), mode))| {
                    let lifetime = if function.return_origin == Some(index) {
                        "'a "
                    } else {
                        ""
                    };
                    if ty.owned() || *mode == UseMode::Modify {
                        let storage = self.rust_type(*ty);
                        let storage = if ty.owned() {
                            storage.replace('&', "&'static ")
                        } else {
                            storage
                        };
                        self.parameter_modes.insert(name.clone(), *mode);
                        match mode {
                            UseMode::Read => format!("v_{name}: &{lifetime}{storage}"),
                            UseMode::Modify => format!("v_{name}: &{lifetime}mut {storage}"),
                            UseMode::Consume => format!("mut v_{name}: {storage}"),
                        }
                    } else {
                        let storage = self.rust_type(*ty);
                        let ty = match *ty {
                            Type::ClassRef(_, true, _) if !lifetime.is_empty() => {
                                storage.replace("'_", lifetime.trim())
                            }
                            Type::ClassRef(_, true, _) => storage,
                            Type::Str | Type::Slice(_) | Type::ClassRef(..) => {
                                storage.replacen('&', &format!("&{lifetime}"), 1)
                            }
                            _ => storage.replace('&', "&'static "),
                        };
                        format!("v_{name}: {ty}")
                    }
                })
                .collect::<Vec<_>>()
                .join(", ");
            let result_lifetime = if function.return_origin.is_some() {
                "'a"
            } else {
                "'static"
            };
            let result = self
                .rust_type(function.result)
                .replace("'_ ", result_lifetime)
                .replace("'_>", &format!("{result_lifetime}>"))
                .replacen('&', &format!("&{result_lifetime} "), 1);
            let generic = if function.return_origin.is_some() {
                "<'a>"
            } else {
                ""
            };
            self.origin(0, function.position);
            if self.verbose && !function.errors.is_empty() {
                let names = function
                    .errors
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(", ");
                self.line(0, format_args!("// Inferred errors: {names}"));
            }
            if self.verbose && function.parameters.iter().any(|(_, ty)| ty.owned()) {
                let modes = &function.modes;
                self.line(0, format_args!("// Parameter modes: {modes:?}"));
            }
            let qualifier = if function.asynchronous { "async " } else { "" };
            self.line(
                0,
                format_args!(
                    "{qualifier}fn {}{generic}({parameters}) -> Result<{result}, CdtError> {{",
                    function.symbol
                ),
            );
            self.block(&function.body, 1);
            if function.result == Type::Void {
                self.line(1, "Ok(())");
            } else {
                self.line(1, "unreachable!(\"checked that this function exits\")");
            }
            self.line(0, "}");
            self.parameter_modes.clear();
        }
    }
}
