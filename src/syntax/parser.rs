use crate::diagnostics::Diagnostic;

use super::{
    ast::{Expression, ExpressionKind, Operator, Program, Statement, StatementKind, Type},
    lexer::{Kind, Token},
};

pub fn parse_recovering(tokens: Vec<Token>, script: bool) -> Result<Program, Vec<Diagnostic>> {
    let mut parser = Parser::new(tokens);
    let program = parser.program(script);
    match (program, parser.errors.is_empty()) {
        (Ok(program), true) => Ok(program),
        (Ok(_), false) => Err(parser.errors),
        (Err(error), _) => {
            parser.errors.push(error);
            Err(parser.errors)
        }
    }
}

pub fn parse_expression(tokens: Vec<Token>) -> Result<Expression, Diagnostic> {
    let mut parser = Parser::new(tokens);
    let value = parser.expression(0)?;
    parser.expect(Kind::End, "unexpected text after macro expression")?;
    Ok(value)
}

struct Parser {
    tokens: std::iter::Peekable<std::vec::IntoIter<Token>>,
    errors: Vec<Diagnostic>,
}

impl Parser {
    fn new(tokens: Vec<Token>) -> Self {
        Self {
            tokens: tokens.into_iter().peekable(),
            errors: Vec::new(),
        }
    }

    fn program(&mut self, script: bool) -> Result<Program, Diagnostic> {
        let position = self.peek().position;
        let mut globals = Vec::new();
        let (result, body) = if script {
            (Type::Void, self.statements(&Kind::End))
        } else {
            while self.peek().kind == Kind::Const {
                globals.push(self.simple_statement()?);
                self.expect(Kind::Newline, "expected a newline after module constant")?;
            }
            self.expect(
                Kind::Func,
                "expected 'func main() -> void:' or use --script",
            )?;
            if self.name()? != "main" {
                return Err(Diagnostic::new(
                    position,
                    "this release of cdt supports only the main function",
                ));
            }
            self.expect(Kind::LeftParen, "expected '(' after main")?;
            self.expect(
                Kind::RightParen,
                "main does not accept parameters in this release of cdt",
            )?;
            self.expect(Kind::Arrow, "expected '->' before the return type")?;
            let result = self.type_name()?;
            if result != Type::Void && result != Type::Int {
                return Err(Diagnostic::new(position, "main must return void or int"));
            }
            (result, self.block()?)
        };
        self.expect(Kind::End, "unexpected content after the entry point")?;
        Ok(Program {
            result,
            position,
            script,
            globals,
            macros: Vec::new(),
            body,
        })
    }
    fn peek(&mut self) -> &Token {
        self.tokens.peek().expect("token stream has an end marker")
    }

    fn take_if(&mut self, kind: &Kind) -> bool {
        self.tokens.next_if(|token| &token.kind == kind).is_some()
    }

    fn expect(&mut self, kind: Kind, message: &str) -> Result<(), Diagnostic> {
        if self.take_if(&kind) {
            Ok(())
        } else {
            Err(Diagnostic::new(self.peek().position, message))
        }
    }

    fn name(&mut self) -> Result<String, Diagnostic> {
        if let Some(Token {
            kind: Kind::Identifier(name),
            ..
        }) = self
            .tokens
            .next_if(|token| matches!(token.kind, Kind::Identifier(_)))
        {
            Ok(name)
        } else {
            Err(Diagnostic::new(
                self.peek().position,
                "expected an identifier",
            ))
        }
    }

    fn type_name(&mut self) -> Result<Type, Diagnostic> {
        let position = self.peek().position;
        match self.name()?.as_str() {
            "int" => Ok(Type::Int),
            "bool" => Ok(Type::Bool),
            "str" => Ok(Type::Str),
            "void" => Ok(Type::Void),
            name => Err(Diagnostic::new(
                position,
                format!("type '{name}' is not supported in this release of cdt"),
            )),
        }
    }

    fn block(&mut self) -> Result<Vec<Statement>, Diagnostic> {
        self.expect(Kind::Colon, "expected ':' before block")?;
        self.expect(Kind::Newline, "expected a newline before block")?;
        self.expect(Kind::Indent, "expected a tab-indented block")?;
        let body = self.statements(&Kind::Dedent);
        self.expect(Kind::Dedent, "expected end of block")?;
        Ok(body)
    }

    fn statements(&mut self, end: &Kind) -> Vec<Statement> {
        let mut statements = Vec::new();
        while &self.peek().kind != end && self.peek().kind != Kind::End {
            if let Err(error) = self.statement_line(&mut statements) {
                self.errors.push(error);
                while !matches!(self.peek().kind, Kind::Newline | Kind::Dedent | Kind::End) {
                    self.tokens.next();
                }
                if &self.peek().kind != end && self.peek().kind != Kind::End {
                    self.tokens.next();
                }
            }
        }
        statements
    }

    fn statement_line(&mut self, statements: &mut Vec<Statement>) -> Result<(), Diagnostic> {
        let position = self.peek().position;
        let kind = if self.take_if(&Kind::If) {
            let mut arms = vec![(self.expression(0)?, self.block()?)];
            while self.take_if(&Kind::Elif) {
                arms.push((self.expression(0)?, self.block()?));
            }
            let alternative = if self.take_if(&Kind::Else) {
                self.block()?
            } else {
                Vec::new()
            };
            StatementKind::If { arms, alternative }
        } else if self.take_if(&Kind::While) {
            StatementKind::While {
                condition: self.expression(0)?,
                body: self.block()?,
            }
        } else {
            loop {
                statements.push(self.simple_statement()?);
                if !self.take_if(&Kind::Semicolon) || self.peek().kind == Kind::Newline {
                    break;
                }
            }
            self.expect(
                Kind::Newline,
                "expected a newline or another statement after ';'",
            )?;
            return Ok(());
        };
        statements.push(Statement { position, kind });
        Ok(())
    }

    fn simple_statement(&mut self) -> Result<Statement, Diagnostic> {
        let position = self.peek().position;
        let mutable = self.take_if(&Kind::Var);
        let kind = if mutable || self.take_if(&Kind::Const) {
            let name = self.name()?;
            self.expect(
                Kind::Colon,
                "expected a type annotation after the binding name",
            )?;
            let declared = self.type_name()?;
            self.expect(Kind::Assign, "expected '=' and an initializer")?;
            StatementKind::Bind {
                name,
                declared,
                mutable,
                value: self.expression(0)?,
            }
        } else if self.take_if(&Kind::Return) {
            let value = match self.peek().kind {
                Kind::Newline | Kind::Semicolon => None,
                _ => Some(self.expression(0)?),
            };
            StatementKind::Return(value)
        } else if self.peek().kind == Kind::Func {
            return Err(Diagnostic::new(
                position,
                "a function declaration is not supported here in this release of cdt",
            ));
        } else {
            let name = self.name()?;
            if self.take_if(&Kind::Assign) {
                StatementKind::Assign {
                    name,
                    value: self.expression(0)?,
                }
            } else {
                let newline = match name.as_str() {
                    "print" => false,
                    "println" => true,
                    _ => {
                        return Err(Diagnostic::new(
                            position,
                            format!("unsupported statement or call '{name}'"),
                        ));
                    }
                };
                self.expect(Kind::LeftParen, "expected '(' after output function")?;
                let value = self.expression(0)?;
                self.expect(Kind::RightParen, "expected ')' after output argument")?;
                StatementKind::Output { value, newline }
            }
        };
        Ok(Statement { position, kind })
    }

    fn expression(&mut self, minimum: u8) -> Result<Expression, Diagnostic> {
        let token = self
            .tokens
            .next_if(|t| !matches!(t.kind, Kind::End | Kind::Newline | Kind::Dedent))
            .ok_or_else(|| Diagnostic::new(self.peek().position, "expected an expression"))?;
        let position = token.position;
        let mut left = match token.kind {
            Kind::LeftParen => {
                let value = self.expression(0)?;
                self.expect(Kind::RightParen, "expected ')' after expression")?;
                value
            }
            Kind::Integer(value) => Expression {
                position,
                kind: ExpressionKind::Integer(value),
            },
            Kind::Text(value) => Expression {
                position,
                kind: ExpressionKind::Text(value),
            },
            Kind::Identifier(name) => {
                let kind = if self.take_if(&Kind::LeftParen) {
                    let argument = self.expression(0)?;
                    self.expect(Kind::RightParen, "expected ')' after macro argument")?;
                    ExpressionKind::Call(name, Box::new(argument))
                } else {
                    ExpressionKind::Name(name)
                };
                Expression { position, kind }
            }
            Kind::True | Kind::False => Expression {
                position,
                kind: ExpressionKind::Boolean(token.kind == Kind::True),
            },
            Kind::Operator(op @ (Operator::Add | Operator::Subtract | Operator::Not)) => {
                let binding = if op == Operator::Not { 3 } else { 6 };
                Expression {
                    position,
                    kind: ExpressionKind::Unary(op, Box::new(self.expression(binding)?)),
                }
            }
            _ => return Err(Diagnostic::new(position, "expected an expression")),
        };

        let mut compared = false;
        while let Kind::Operator(op) = self.peek().kind {
            let Some(binding) = Self::precedence(op) else {
                break;
            };
            if binding < minimum {
                break;
            }
            let operator = self.tokens.next().unwrap();
            if op.is_comparison() && compared {
                return Err(Diagnostic::new(
                    operator.position,
                    "comparisons cannot be chained; use 'and'",
                ));
            }
            compared = op.is_comparison();
            let right = self.expression(binding + 1)?;
            left = Expression {
                position: operator.position,
                kind: ExpressionKind::Binary(Box::new(left), op, Box::new(right)),
            };
        }
        Ok(left)
    }

    fn precedence(op: Operator) -> Option<u8> {
        Some(match op {
            Operator::Or => 1,
            Operator::And => 2,
            Operator::Equal
            | Operator::NotEqual
            | Operator::Less
            | Operator::LessEqual
            | Operator::Greater
            | Operator::GreaterEqual => 3,
            Operator::Add | Operator::Subtract => 4,
            Operator::Multiply | Operator::Divide | Operator::Remainder => 5,
            Operator::Not => return None,
        })
    }
}
