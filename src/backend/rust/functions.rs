use crate::ir::{Program, StatementKind};

use super::{Emitter, rust_type};

impl Emitter {
    pub(super) fn functions(&mut self, program: &Program) {
        for statement in &program.globals {
            if let StatementKind::Bind {
                symbol,
                global: true,
                value,
                ..
            } = &statement.kind
            {
                let storage = rust_type(value.ty).replace('&', "&'static ");
                self.line(0, format_args!("static g_{symbol}: std::sync::OnceLock<{storage}> = std::sync::OnceLock::new();"));
            }
        }
        for function in &program.functions {
            let parameters = function
                .parameters
                .iter()
                .map(|(name, ty)| {
                    let ty = rust_type(*ty).replace("&str", "&'static str");
                    format!("v_{name}: {ty}")
                })
                .collect::<Vec<_>>()
                .join(", ");
            let result = rust_type(function.result).replace("&str", "&'static str");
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
            self.line(
                0,
                format_args!(
                    "fn {}({parameters}) -> Result<{result}, CdtError> {{",
                    function.symbol
                ),
            );
            self.block(&function.body, 1);
            if function.result == crate::ir::Type::Void {
                self.line(1, "Ok(())");
            } else {
                self.line(1, "unreachable!(\"checked that this function exits\")");
            }
            self.line(0, "}");
        }
    }
}
