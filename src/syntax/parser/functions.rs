use crate::{
    diagnostics::Diagnostic,
    ir::Type,
    syntax::ast::{Function, Parameter},
};

use super::{Kind, Parser, Program, StatementKind};

impl Parser {
    pub(super) fn program(&mut self, script: bool) -> Result<Program, Diagnostic> {
        let position = self.peek().position;
        let mut program = Program {
            result: Type::Void,
            position,
            script,
            globals: Vec::new(),
            functions: Vec::new(),
            macros: Vec::new(),
            body: Vec::new(),
        };
        let mut main = false;
        while self.peek().kind != Kind::End {
            if self.peek().kind == Kind::Func {
                let function = self.function()?;
                if function.name == "main" {
                    if script
                        || main
                        || !function.parameters.is_empty()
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
            } else if script {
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
        if !script && !main {
            return Err(Diagnostic::new(
                position,
                "an executable requires 'func main() -> void:'",
            ));
        }
        Ok(program)
    }

    fn function(&mut self) -> Result<Function, Diagnostic> {
        let position = self.tokens.next().unwrap().position;
        let name = self.name()?;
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
        let body = self.block()?;
        Ok(Function {
            name,
            position,
            parameters,
            result,
            body,
        })
    }
}
