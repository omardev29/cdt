use crate::{
    diagnostics::Diagnostic,
    ir::{Number, Operator, RangeMember, Type},
};

use super::{
    ast::{Argument, Expression, ExpressionKind, Program, Statement, StatementKind},
    lexer::{Kind, Token},
};

mod classes;
mod enums;
mod flow;
mod functions;
mod generics;
mod interpolation;
mod modules;
mod range;

pub const PRELUDE_CALLS: [&str; 6] = ["print", "println", "convert", "range", "len", "String"];

pub fn parse_recovering(
    tokens: Vec<Token>,
    script: bool,
    module: bool,
) -> Result<Program, Vec<Diagnostic>> {
    let mut parser = Parser::new(tokens);
    let program = parser.program(script, module);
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
    tokens: Tokens,
    function_names: std::collections::HashSet<String>,
    imported_names: std::collections::HashSet<String>,
    class_types: std::collections::HashMap<String, usize>,
    pending_classes: Vec<(super::ast::Path, usize)>,
    enum_types: std::collections::HashMap<String, usize>,
    type_variables: std::collections::HashMap<String, usize>,
    errors: Vec<Diagnostic>,
}

impl Parser {
    fn new(tokens: Vec<Token>) -> Self {
        let enum_types: std::collections::HashMap<_, _> = tokens
            .windows(2)
            .filter_map(|pair| match (&pair[0].kind, &pair[1].kind) {
                (Kind::Enum, Kind::Identifier(name)) => Some((name.clone(), pair[0].position.line)),
                _ => None,
            })
            .collect();
        let mut class_types = tokens
            .windows(2)
            .filter_map(|pair| match (&pair[0].kind, &pair[1].kind) {
                (Kind::Class, Kind::Identifier(name)) => {
                    Some((name.clone(), pair[0].position.line))
                }
                _ => None,
            })
            .collect::<std::collections::HashMap<_, _>>();
        let class_names: Vec<_> = class_types.keys().cloned().collect();
        for pair in tokens.windows(3) {
            if let (Kind::Static, Kind::Class, Kind::Identifier(name)) =
                (&pair[0].kind, &pair[1].kind, &pair[2].kind)
            {
                class_types.remove(name);
            }
        }
        Self {
            function_names: tokens
                .windows(2)
                .filter_map(|pair| match (&pair[0].kind, &pair[1].kind) {
                    (Kind::Func, Kind::Identifier(name)) => Some(name.clone()),
                    _ => None,
                })
                .collect(),
            tokens: Tokens(tokens.into()),
            imported_names: enum_types
                .keys()
                .cloned()
                .chain(class_names)
                .chain(["Path".into(), "Rng".into()])
                .collect(),
            enum_types,
            class_types,
            pending_classes: Vec::new(),
            type_variables: Default::default(),
            errors: Vec::new(),
        }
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
            let token = self.peek();
            let error = Diagnostic::new(token.position, message);
            let keyword = match kind {
                Kind::Func => "func",
                Kind::In => "in",
                Kind::Else => "else",
                _ => return Err(error),
            };
            if let Kind::Identifier(name) = &token.kind {
                Err(error.suggest(name, [keyword]))
            } else {
                Err(error)
            }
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
        if self.take_if(&Kind::LeftBracket) {
            return self.fixed_type();
        }
        let position = self.peek().position;
        let mut name = self.name()?;
        if let Some(&id) = self.type_variables.get(&name) {
            return Ok(Type::Generic(id));
        }
        if name == "Ref" {
            return self.reference_type();
        }
        if let Some(&id) = self.class_types.get(&name) {
            return Ok(Type::Class(id));
        }
        if let Some(&id) = self.enum_types.get(&name) {
            return Ok(Type::Enum(id));
        }
        if matches!(
            name.as_str(),
            "Slice" | "Array" | "Dictionary" | "Option" | "Result"
        ) {
            self.expect(Kind::LeftBracket, "expected '[' after the type constructor")?;
            let item_position = self.peek().position;
            let element = self.type_name()?;
            let first = match (name.as_str(), element) {
                ("Array", Type::Array(crate::ir::Atom::Number(n)))
                    if n != crate::ir::Number::U8 =>
                {
                    Some(crate::ir::Atom::NumericRow(n))
                }
                ("Array", Type::Array(crate::ir::Atom::Bool)) => Some(crate::ir::Atom::BoolRow),
                _ => element.atom(),
            }
            .ok_or_else(|| {
                Diagnostic::new(
                    item_position,
                    "this type constructor currently requires scalar arguments",
                )
            })?;
            let ty = match name.as_str() {
                "Slice" => Type::Slice(first),
                "Array" if first != crate::ir::Atom::Void => Type::Array(first),
                "Dictionary" => {
                    self.expect(Kind::Comma, "expected ',' before the dictionary value type")?;
                    let item = self
                        .type_name()?
                        .atom()
                        .filter(|item| *item != crate::ir::Atom::Void);
                    let Some(item) = item.filter(|_| first.key()) else {
                        return Err(Diagnostic::new(
                            position,
                            "invalid dictionary key or value type",
                        ));
                    };
                    Type::Dictionary(first, item)
                }
                "Array" => {
                    return Err(Diagnostic::new(
                        position,
                        "an array element needs a value type",
                    ));
                }
                "Option" => Type::Option(first),
                _ => {
                    self.expect(Kind::Comma, "expected ',' before the error type")?;
                    let error_position = self.peek().position;
                    let error = self
                        .type_name()?
                        .atom()
                        .filter(|ty| *ty != crate::ir::Atom::Void)
                        .ok_or_else(|| {
                            Diagnostic::new(error_position, "expected a scalar error type")
                        })?;
                    match (first, error) {
                        (crate::ir::Atom::Number(n), crate::ir::Atom::ConversionError) => {
                            Type::Conversion(n)
                        }
                        _ => Type::Result(first, error),
                    }
                }
            };
            self.expect(Kind::RightBracket, "expected ']' after type arguments")?;
            return Ok(ty);
        }
        if self.imported_names.contains(&name) || self.imported_names.contains("*") {
            let start = name.clone();
            self.qualified_tail(&mut name)?;
            if name != start
                || !matches!(
                    name.as_str(),
                    "File"
                        | "Path"
                        | "Rng"
                        | "Schedule"
                        | "Planner"
                        | "Watcher"
                        | "WatchEvent"
                        | "Variant"
                        | "Range"
                        | "bool"
                        | "str"
                        | "String"
                        | "void"
                        | "ConversionError"
                        | "BoundsError"
                ) && Number::from_name(&name).is_none()
                    && crate::ir::StdError::from_name(&name).is_none()
            {
                let id = usize::MAX - self.pending_classes.len();
                self.pending_classes.push((
                    super::ast::Path {
                        parts: name.split('.').map(str::to_owned).collect(),
                        position,
                    },
                    id,
                ));
                return Ok(Type::Class(id));
            }
        }
        match name.as_str() {
            "bool" => Ok(Type::Bool),
            "str" => Ok(Type::Str),
            "String" => Ok(Type::String),
            "File" => Ok(Type::File),
            "Path" => Ok(Type::Path),
            "Rng" => Ok(Type::Rng),
            "Schedule" => Ok(Type::Schedule),
            "Planner" => Ok(Type::Planner),
            "Watcher" => Ok(Type::Watcher),
            "WatchEvent" => Ok(Type::WatchEvent),
            name if let Some(error) = crate::ir::StdError::from_name(name) => {
                Ok(Type::StdError(error))
            }
            "Variant" => Ok(Type::Variant),
            "Range" => Ok(Type::Range),
            "ConversionError" => Ok(Type::ConversionError),
            "BoundsError" => Ok(Type::BoundsError),
            "void" => Ok(Type::Void),
            name => Number::from_name(name).map(Type::Number).ok_or_else(|| {
                Diagnostic::new(
                    position,
                    format!("type '{name}' is not supported in this release of cdt"),
                )
                .suggest(
                    name,
                    [
                        "bool", "str", "Range", "void", "int", "float", "i8", "i16", "i32", "i64",
                        "u8", "u16", "u32", "u64", "f32", "f64",
                    ],
                )
            }),
        }
    }

    fn block(&mut self) -> Result<Vec<Statement>, Diagnostic> {
        self.expect(Kind::Colon, "expected ':' before block")?;
        self.indented_block()
    }

    fn indented_block(&mut self) -> Result<Vec<Statement>, Diagnostic> {
        self.expect(Kind::Newline, "expected a newline before block")?;
        self.expect(Kind::Indent, "expected a tab-indented block")?;
        let body = self.statements(&Kind::Dedent);
        self.expect(Kind::Dedent, "expected end of block")?;
        Ok(body)
    }

    fn statements(&mut self, end: &Kind) -> Vec<Statement> {
        let mut statements = Vec::new();
        while &self.peek().kind != end && self.peek().kind != Kind::End {
            self.recovering_line(&mut statements, end);
        }
        statements
    }

    fn recovering_line(&mut self, statements: &mut Vec<Statement>, end: &Kind) {
        if let Err(error) = self.statement_line(statements) {
            self.errors.push(error);
            self.recover_statement(end);
        }
    }

    fn recover_statement(&mut self, end: &Kind) {
        while !matches!(self.peek().kind, Kind::Newline | Kind::Dedent | Kind::End) {
            self.tokens.next();
        }
        if &self.peek().kind != end && self.peek().kind != Kind::End {
            self.tokens.next();
        }
        if self.take_if(&Kind::Indent) {
            let mut depth = 1;
            while depth != 0 && self.peek().kind != Kind::End {
                match self.tokens.next().unwrap().kind {
                    Kind::Indent => depth += 1,
                    Kind::Dedent => depth -= 1,
                    _ => {}
                }
            }
        }
    }

    fn statement_line(&mut self, statements: &mut Vec<Statement>) -> Result<(), Diagnostic> {
        while self.take_if(&Kind::At) {
            let at = self.peek().position;
            if self.name()? != "invariant" {
                return Err(Diagnostic::new(at, "expected @invariant before a loop"));
            }
            self.expect(Kind::LeftParen, "expected '(' after @invariant")?;
            let value = self.expression(0)?;
            self.expect(Kind::RightParen, "expected ')' after invariant")?;
            self.expect(Kind::Newline, "expected newline after invariant")?;
            if !matches!(self.peek().kind, Kind::At | Kind::While | Kind::For) {
                return Err(Diagnostic::new(
                    at,
                    "@invariant must immediately precede while or for",
                ));
            }
            statements.push(Statement {
                position: at,
                kind: StatementKind::Discard(Expression {
                    position: at,
                    kind: ExpressionKind::Call(
                        "#contract_invariant".into(),
                        vec![Argument { name: None, value }],
                        vec![],
                    ),
                }),
            });
        }
        let position = self.peek().position;
        let kind = if self.peek().kind == Kind::Func {
            StatementKind::Nested(self.function(false, false)?)
        } else if self.take_if(&Kind::If) {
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
        } else if self.take_if(&Kind::Try) {
            self.try_block()?
        } else if self.take_if(&Kind::Match) {
            self.match_block()?
        } else if self.take_if(&Kind::While) {
            StatementKind::While {
                condition: self.expression(0)?,
                body: self.block()?,
            }
        } else if self.take_if(&Kind::For) {
            let (name, name_position, declared, pair) = if self.take_if(&Kind::LeftParen) {
                let [first, second] = self.pair_pattern()?;
                (first.name, first.position, Some(first.ty), Some(second))
            } else {
                let position = self.peek().position;
                let name = self.name()?;
                let ty = if self.take_if(&Kind::Colon) {
                    Some(self.type_name()?)
                } else {
                    None
                };
                (name, position, ty, None)
            };
            self.expect(Kind::In, "expected 'in' after loop binding")?;
            let iterable = self.expression(0)?;
            let end = if self.take_if(&Kind::Range) {
                Some(self.expression(0)?)
            } else {
                None
            };
            StatementKind::For {
                pair,
                name,
                name_position,
                declared,
                iterable,
                end,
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
        let inline = self.take_if(&Kind::Inline);
        let inferred = self.take_if(&Kind::Auto);
        let mutable = inferred || self.take_if(&Kind::Var);
        let static_value = !mutable && self.take_if(&Kind::Constexpr);
        let kind = if mutable || static_value || self.take_if(&Kind::Const) {
            let name_position = self.peek().position;
            let name = self.name()?;
            let declared = if inferred {
                if self.peek().kind == Kind::Colon {
                    return Err(Diagnostic::new(
                        self.peek().position,
                        "'auto' infers its type from the initializer",
                    )
                    .with_help(
                        "remove the type annotation or use 'var' to write the type explicitly",
                    ));
                }
                None
            } else {
                self.expect(
                    Kind::Colon,
                    "expected a type annotation after the binding name",
                )?;
                Some(self.type_name()?)
            };
            self.expect(Kind::Assign, "expected '=' and an initializer")?;
            StatementKind::Bind {
                name,
                name_position,
                declared,
                mutable,
                static_value,
                value: self.expression(0)?,
            }
        } else if inline {
            return Err(Diagnostic::new(
                position,
                "expected a binding after 'inline'",
            ));
        } else if self.take_if(&Kind::Break) {
            StatementKind::Break
        } else if self.take_if(&Kind::Continue) {
            StatementKind::Continue
        } else if self.take_if(&Kind::Using) {
            let path = self.symbol_path()?;
            self.imported_names
                .insert(path.parts.last().unwrap().clone());
            StatementKind::Using(path)
        } else if self.take_if(&Kind::Throw) {
            StatementKind::Throw(self.expression(0)?)
        } else if self.take_if(&Kind::Return) {
            let value = match self.peek().kind {
                Kind::Newline | Kind::Semicolon => None,
                _ => Some(self.expression(0)?),
            };
            StatementKind::Return(value)
        } else if self.peek().kind == Kind::Await {
            StatementKind::Discard(self.expression(0)?)
        } else if matches!(self.peek().kind, Kind::Func | Kind::Async) {
            return Err(Diagnostic::new(
                position,
                "a function declaration is not supported here in this release of cdt",
            ));
        } else {
            let mut name = self.name()?;
            if self.imported_names.contains(&name) {
                self.qualified_tail(&mut name)?;
            }
            if self.take_if(&Kind::Assign) {
                StatementKind::Assign {
                    name,
                    value: self.expression(0)?,
                }
            } else if let Some(Token {
                kind: Kind::Compound(operator),
                position,
            }) = self
                .tokens
                .next_if(|token| matches!(token.kind, Kind::Compound(_)))
            {
                let left = Box::new(Expression {
                    position,
                    kind: ExpressionKind::Name(name.clone()),
                });
                let right = Box::new(self.expression(0)?);
                StatementKind::Assign {
                    name,
                    value: Expression {
                        position,
                        kind: ExpressionKind::Binary(left, operator, right),
                    },
                }
            } else if matches!(self.peek().kind, Kind::Dot | Kind::LeftBracket) {
                let value = self.postfix(
                    Expression {
                        position,
                        kind: ExpressionKind::Name(name),
                    },
                    0,
                )?;
                let assign = self.take_if(&Kind::Assign);
                let compound = if let Kind::Compound(operator) = self.peek().kind {
                    self.tokens.next();
                    Some(operator)
                } else {
                    None
                };
                if assign || compound.is_some() {
                    match value.kind {
                        ExpressionKind::RangeIndex(owner, index) => StatementKind::AssignIndex {
                            compound,
                            owner: *owner,
                            index: *index,
                            value: self.expression(0)?,
                        },
                        ExpressionKind::Member(owner, name, None) => {
                            StatementKind::AssignMember(owner, name, compound, self.expression(0)?)
                        }
                        _ => {
                            return Err(Diagnostic::new(
                                value.position,
                                "expected an indexed or field assignment destination",
                            ));
                        }
                    }
                } else {
                    StatementKind::Discard(value)
                }
            } else if (matches!(
                name.as_str(),
                "convert"
                    | "range"
                    | "len"
                    | "same_ref"
                    | "Some"
                    | "None"
                    | "Ok"
                    | "Err"
                    | "String"
            ) || self.function_names.contains(&name)
                || crate::ir::Native::lookup(&name).is_some()
                || self.imported_names.contains(&name)
                || name.contains('.')
                || self.imported_names.contains("*"))
            {
                let value = self.call(name, position)?;
                let value = self.postfix(value, 0)?;
                StatementKind::Discard(value)
            } else {
                let error =
                    Diagnostic::new(position, format!("unsupported statement or call '{name}'"));
                return Err(if self.starts_call() {
                    match crate::ir::Native::import_help(&name) {
                        Some(help) => error.with_help(help),
                        None => error.suggest(
                            &name,
                            PRELUDE_CALLS.into_iter().chain(
                                crate::ir::Native::ALL
                                    .iter()
                                    .filter(|op| op.in_prelude())
                                    .map(|op| op.names().1),
                            ),
                        ),
                    }
                } else {
                    error.suggest(
                        &name,
                        [
                            "auto",
                            "var",
                            "const",
                            "constexpr",
                            "inline",
                            "return",
                            "while",
                            "for",
                            "if",
                            "elif",
                            "else",
                            "break",
                            "continue",
                        ],
                    )
                });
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
            Kind::LeftBracket => self.fixed_literal(position)?,
            Kind::Interpolated(parts) => self.interpolation(parts, position)?,
            Kind::LeftBrace => self.dictionary_literal(position)?,
            Kind::LeftParen => {
                let value = self.expression(0)?;
                self.expect(Kind::RightParen, "expected ')' after expression")?;
                value
            }
            Kind::Integer(value) => Expression {
                position,
                kind: ExpressionKind::Integer(value),
            },
            Kind::Float(value) => Expression {
                position,
                kind: ExpressionKind::Float(value),
            },
            Kind::Text(value) => Expression {
                position,
                kind: ExpressionKind::Text(value),
            },
            Kind::Identifier(name) if self.starts_call() => self.call(name, position)?,
            Kind::Identifier(name) => Expression {
                position,
                kind: ExpressionKind::Name(name),
            },
            Kind::Await => Expression {
                position,
                kind: ExpressionKind::Call(
                    "#await".into(),
                    vec![super::ast::Argument {
                        name: None,
                        value: self.expression(16)?,
                    }],
                    Vec::new(),
                ),
            },
            Kind::Null => Expression {
                position,
                kind: ExpressionKind::Null,
            },
            Kind::True | Kind::False => Expression {
                position,
                kind: ExpressionKind::Boolean(token.kind == Kind::True),
            },
            Kind::Operator(
                op @ (Operator::Add | Operator::Subtract | Operator::Not | Operator::Complement),
            ) => {
                let binding = if op == Operator::Not { 4 } else { 14 };
                Expression {
                    position,
                    kind: ExpressionKind::Unary(op, Box::new(self.expression(binding)?)),
                }
            }
            _ => return Err(Diagnostic::new(position, "expected an expression")),
        };

        let mut compared = false;
        loop {
            left = self.postfix(left, minimum)?;
            let op = match self.peek().kind {
                Kind::Operator(Operator::Not) => Operator::NotIn,
                Kind::Operator(op) => op,
                Kind::In => Operator::In,
                _ => break,
            };
            let Some(binding) = Self::precedence(op) else {
                break;
            };
            if binding < minimum {
                break;
            }
            let operator = self.tokens.next().unwrap();
            if op == Operator::NotIn {
                self.expect(Kind::In, "expected 'in' after infix 'not'")?;
            }
            if op.is_comparison() && compared {
                return Err(Diagnostic::new(
                    operator.position,
                    "comparisons cannot be chained; use 'and'",
                ));
            }
            compared = op.is_comparison();
            let right = self.expression(binding + u8::from(op != Operator::Power))?;
            left = Expression {
                position: operator.position,
                kind: ExpressionKind::Binary(Box::new(left), op, Box::new(right)),
            };
        }
        if minimum == 0 && self.take_if(&Kind::If) {
            let position = left.position;
            let condition = Box::new(self.expression(0)?);
            self.expect(Kind::Else, "expected 'else' in conditional expression")?;
            let no = Box::new(self.expression(0)?);
            left = Expression {
                position,
                kind: ExpressionKind::Select {
                    condition,
                    yes: Box::new(left),
                    no,
                },
            };
        }
        Ok(left)
    }

    fn starts_call(&self) -> bool {
        self.tokens
            .peek()
            .is_some_and(|token| token.kind == Kind::LeftParen)
            || self.has_double_colon()
    }

    fn has_double_colon(&self) -> bool {
        match (self.tokens.0.front(), self.tokens.0.get(1)) {
            (Some(first), Some(second)) => {
                first.kind == Kind::Colon
                    && second.kind == Kind::Colon
                    && first.position.line == second.position.line
                    && first.position.column + 1 == second.position.column
            }
            _ => false,
        }
    }

    fn call(
        &mut self,
        name: String,
        position: crate::diagnostics::Position,
    ) -> Result<Expression, Diagnostic> {
        let types = self.explicit_types()?;
        self.expect(Kind::LeftParen, "expected '(' after call name")?;
        let kind = match name.as_str() {
            "convert" => {
                let value = Box::new(self.expression(0)?);
                self.expect(
                    Kind::Comma,
                    "expected a target type after the conversion value",
                )?;
                let target = self.numeric_type()?;
                self.expect(Kind::RightParen, "expected ')' after call arguments")?;
                ExpressionKind::Convert {
                    value,
                    target,
                    checked: true,
                }
            }
            "len" => {
                let value = Box::new(self.expression(0)?);
                self.expect(Kind::RightParen, "expected ')' after call arguments")?;
                ExpressionKind::RangeMember(value, RangeMember::Length)
            }
            _ => {
                let arguments = self.call_arguments()?;
                if name == "range" {
                    if arguments.is_empty() {
                        return Err(Diagnostic::new(
                            position,
                            "range() takes at least one argument",
                        ));
                    }
                    if let Some(extra) = arguments.get(3) {
                        return Err(Diagnostic::new(
                            extra.value.position,
                            "range() takes one, two, or three arguments",
                        ));
                    }
                    ExpressionKind::Range(
                        arguments
                            .into_iter()
                            .map(|arg| {
                                if arg.name.is_some() {
                                    Err(Diagnostic::new(
                                        arg.value.position,
                                        "range() takes positional arguments",
                                    ))
                                } else {
                                    Ok(arg.value)
                                }
                            })
                            .collect::<Result<_, _>>()?,
                    )
                } else {
                    ExpressionKind::Call(name, arguments, types)
                }
            }
        };
        Ok(Expression { position, kind })
    }

    fn call_arguments(&mut self) -> Result<Vec<Argument>, Diagnostic> {
        let mut arguments = Vec::new();
        while !self.take_if(&Kind::RightParen) {
            let name = if matches!(
                self.tokens.0.front().map(|token| &token.kind),
                Some(Kind::Identifier(_))
            ) && self
                .tokens
                .0
                .get(1)
                .is_some_and(|token| token.kind == Kind::Colon)
                && !self
                    .tokens
                    .0
                    .get(2)
                    .is_some_and(|token| token.kind == Kind::Colon)
            {
                let name = self.name()?;
                self.take_if(&Kind::Colon);
                Some(name)
            } else {
                None
            };
            arguments.push(Argument {
                name,
                value: self.expression(0)?,
            });
            if !self.take_if(&Kind::Comma) {
                self.expect(Kind::RightParen, "expected ',' or ')' after call argument")?;
                break;
            }
        }
        Ok(arguments)
    }

    fn numeric_type(&mut self) -> Result<Number, Diagnostic> {
        let position = self.peek().position;
        self.type_name()?
            .number()
            .ok_or_else(|| Diagnostic::new(position, "expected a numeric type"))
    }

    fn postfix(&mut self, mut value: Expression, minimum: u8) -> Result<Expression, Diagnostic> {
        loop {
            let position = self.peek().position;
            if self.take_if(&Kind::LeftBracket) {
                value = self.range_subscript(value, position)?;
            } else if self.peek().kind == Kind::Dot {
                if let ExpressionKind::Name(name) = &mut value.kind
                    && self.imported_names.contains(name)
                {
                    self.qualified_tail(name)?;
                    if self.starts_call() {
                        value = self.call(std::mem::take(name), value.position)?;
                    }
                    continue;
                }
                self.take_if(&Kind::Dot);
                value = self.range_member(value)?;
            } else if minimum <= 15 && self.take_if(&Kind::Question) {
                value = Expression {
                    position,
                    kind: ExpressionKind::Propagate(Box::new(value)),
                };
            } else if minimum <= 12 && self.take_if(&Kind::As) {
                let target = self.numeric_type()?;
                value = Expression {
                    position,
                    kind: ExpressionKind::Convert {
                        value: Box::new(value),
                        target,
                        checked: false,
                    },
                };
            } else {
                return Ok(value);
            }
        }
    }

    fn precedence(op: Operator) -> Option<u8> {
        Some(match op {
            Operator::Or | Operator::Nor => 1,
            Operator::Xor | Operator::Xnor => 2,
            Operator::And => 3,
            Operator::Equal
            | Operator::NotEqual
            | Operator::Less
            | Operator::LessEqual
            | Operator::Greater
            | Operator::GreaterEqual
            | Operator::In
            | Operator::NotIn => 5,
            Operator::BitOr => 6,
            Operator::BitXor => 7,
            Operator::BitAnd => 8,
            Operator::ShiftLeft | Operator::ShiftRight => 9,
            Operator::Add | Operator::Subtract => 10,
            Operator::Multiply | Operator::Divide | Operator::Remainder => 11,
            Operator::Power => 14,
            Operator::Not | Operator::Complement => return None,
        })
    }
}

struct Tokens(std::collections::VecDeque<Token>);

impl Tokens {
    fn peek(&self) -> Option<&Token> {
        self.0.front()
    }

    fn next(&mut self) -> Option<Token> {
        self.0.pop_front()
    }

    fn next_if(&mut self, predicate: impl FnOnce(&Token) -> bool) -> Option<Token> {
        if self.peek().is_some_and(predicate) {
            self.next()
        } else {
            None
        }
    }
}
