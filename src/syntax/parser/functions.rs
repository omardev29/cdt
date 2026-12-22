use crate::{
    diagnostics::Diagnostic,
    ir::Type,
    syntax::ast::{Contract, Function, Parameter},
};

use super::{Kind, Parser, Program, StatementKind};

impl Parser {
    pub(super) fn program(&mut self, script: bool, module: bool) -> Result<Program, Diagnostic> {
        let position = self.peek().position;
        let mut program = Program {
            result: Type::Void,
            position,
            script,
            globals: Vec::new(),
            imports: Vec::new(),
            using: Vec::new(),
            private_static: Default::default(),
            exported_values: Default::default(),
            functions: Vec::new(),
            enums: Vec::new(),
            classes: Vec::new(),
            class_types: Vec::new(),
            macros: Vec::new(),
            body: Vec::new(),
        };
        let mut main = false;
        while self.peek().kind != Kind::End {
            let contracts = self.contracts()?;
            let exported = self.take_if(&Kind::Export);
            if !contracts.is_empty() && self.peek().kind != Kind::Func {
                return Err(Diagnostic::new(
                    self.peek().position,
                    "contracts must annotate a synchronous function",
                ));
            }
            if matches!(
                self.peek().kind,
                Kind::Class | Kind::Abstract | Kind::Static
            ) {
                let class = self.class(exported)?;
                if program
                    .classes
                    .iter()
                    .any(|previous| previous.name == class.name)
                {
                    return Err(Diagnostic::new(
                        class.position,
                        "duplicate class declaration",
                    ));
                }
                program.classes.push(class);
                continue;
            }
            if self.peek().kind == Kind::Enum {
                let enumeration = self.enumeration(exported)?;
                if program
                    .enums
                    .iter()
                    .any(|previous| previous.name == enumeration.name)
                {
                    return Err(Diagnostic::new(
                        enumeration.position,
                        "duplicate enum declaration",
                    ));
                }
                program.enums.push(enumeration);
                continue;
            }
            if !exported && self.take_if(&Kind::Import) {
                program.imports.push(self.import()?);
                continue;
            }
            if (exported || !script) && self.take_if(&Kind::Using) {
                let path = self.symbol_path()?;
                self.imported_names
                    .insert(path.parts.last().unwrap().clone());
                self.expect(Kind::Newline, "expected a newline after using")?;
                program.using.push((exported, path));
                continue;
            }
            if exported
                && !matches!(
                    self.peek().kind,
                    Kind::Func | Kind::Async | Kind::Const | Kind::Constexpr | Kind::Inline
                )
            {
                return Err(Diagnostic::new(
                    self.peek().position,
                    "expected an exportable declaration",
                ));
            }
            if matches!(self.peek().kind, Kind::Async | Kind::Func) {
                let asynchronous = self.take_if(&Kind::Async);
                if self.peek().kind != Kind::Func {
                    return Err(Diagnostic::new(
                        self.peek().position,
                        "expected 'func' after 'async'",
                    ));
                }
                let mut function = self.function(exported, false)?;
                function.asynchronous = asynchronous;
                function.contracts = contracts;
                if asynchronous && function.name == "main" {
                    return Err(Diagnostic::new(
                        function.position,
                        "main is synchronous; use std.task.run to start a coroutine",
                    ));
                }
                if function.name == "main" {
                    if !function.contracts.is_empty() {
                        return Err(Diagnostic::new(
                            function.position,
                            "annotate a separate function called by main",
                        ));
                    }
                    if script
                        || module
                        || main
                        || !function.parameters.is_empty()
                        || !function.generics.is_empty()
                        || !matches!(function.result, Type::Void | Type::INT)
                    {
                        return Err(Diagnostic::new(
                            function.position,
                            "main must be unique, parameterless, and return void or int in executable mode",
                        ));
                    }
                    main = true;
                    program.position = function.position;
                    program.result = function.result;
                    program.body = function.body;
                } else {
                    program.functions.push(function);
                }
            } else if script && !exported {
                self.recovering_line(&mut program.body, &Kind::End);
            } else if matches!(
                self.peek().kind,
                Kind::Const | Kind::Constexpr | Kind::Inline | Kind::Auto
            ) {
                let declaration = self.simple_statement()?;
                if matches!(declaration.kind, StatementKind::Bind { declared: None, .. }) {
                    return Err(Diagnostic::new(
                        declaration.position,
                        "'auto' declares local variables. Use it inside a function or script.",
                    ));
                }
                if exported {
                    if let StatementKind::Bind {
                        name,
                        mutable: false,
                        ..
                    } = &declaration.kind
                    {
                        program.exported_values.insert(name.clone());
                    } else {
                        return Err(Diagnostic::new(
                            declaration.position,
                            "only immutable module bindings can be exported",
                        ));
                    }
                }
                program.globals.push(declaration);
                self.expect(Kind::Newline, "expected a newline after module constant")?;
            } else {
                self.expect(
                    Kind::Func,
                    "expected 'func main() -> void:' or use --script",
                )?;
                unreachable!("non-function token");
            }
        }
        if !script && !module && !main {
            return Err(Diagnostic::new(
                position,
                "an executable requires 'func main() -> void:'",
            ));
        }
        program.class_types = std::mem::take(&mut self.pending_classes);
        Ok(program)
    }

    fn contracts(&mut self) -> Result<Vec<Contract>, Diagnostic> {
        let mut contracts = Vec::new();
        while self.take_if(&Kind::At) {
            let at = self.peek().position;
            let name = self.name()?;
            let ensures = match name.as_str() {
                "requires" => false,
                "ensures" => true,
                _ => return Err(Diagnostic::new(at, "expected @requires or @ensures")),
            };
            self.expect(
                Kind::LeftParen,
                "expected '(' before the contract predicate",
            )?;
            let predicate = self.expression(0)?;
            self.expect(
                Kind::RightParen,
                "expected ')' after the contract predicate",
            )?;
            self.expect(Kind::Newline, "expected a newline after the contract")?;
            contracts.push(Contract { ensures, predicate });
        }
        Ok(contracts)
    }

    pub(super) fn function(
        &mut self,
        exported: bool,
        abstract_method: bool,
    ) -> Result<Function, Diagnostic> {
        let position = self.tokens.next().unwrap().position;
        let name = self.name()?;
        let outer_types = std::mem::take(&mut self.type_variables);
        let generics = self.generic_parameters()?;
        self.expect(Kind::LeftParen, "expected '(' after function name")?;
        let mut parameters = Vec::new();
        let mut optional = false;
        while !self.take_if(&Kind::RightParen) {
            if parameters
                .last()
                .is_some_and(|param: &Parameter| param.variadic)
            {
                return Err(Diagnostic::new(
                    self.peek().position,
                    "a variadic parameter must be last",
                ));
            }
            let position = self.peek().position;
            let variadic = self.take_if(&Kind::Ellipsis);
            let name = self.name()?;
            self.expect(Kind::Colon, "expected a parameter type annotation")?;
            let ty = self.type_name()?;
            if ty == Type::Void || (variadic && ty.atom().is_none()) {
                return Err(Diagnostic::new(position, "invalid type for this parameter"));
            }
            let default = if self.take_if(&Kind::Assign) {
                if variadic {
                    return Err(Diagnostic::new(
                        position,
                        "a variadic parameter has no default",
                    ));
                }
                optional = true;
                Some(self.expression(0)?)
            } else {
                if optional && !variadic {
                    return Err(Diagnostic::new(
                        position,
                        "required parameters precede default parameters",
                    ));
                }
                None
            };
            parameters.push(Parameter {
                name,
                position,
                ty,
                default,
                variadic,
            });
            if !self.take_if(&Kind::Comma) {
                self.expect(Kind::RightParen, "expected ')' after parameters")?;
                break;
            }
        }
        self.expect(Kind::Arrow, "expected '->' before the return type")?;
        let result = self.type_name()?;
        let body = if abstract_method {
            self.expect(Kind::Newline, "an abstract method has no body")?;
            Vec::new()
        } else {
            self.block()?
        };
        self.type_variables = outer_types;
        Ok(Function {
            contracts: Vec::new(),
            asynchronous: false,
            generics,
            exported,
            member: None,
            aliases: Vec::new(),
            name,
            position,
            parameters,
            result,
            body,
        })
    }
}
