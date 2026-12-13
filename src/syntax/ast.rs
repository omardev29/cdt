use crate::diagnostics::Position;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Type {
    Int,
    Bool,
    Str,
    Void,
}

impl std::fmt::Display for Type {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str(match self {
            Self::Int => "int",
            Self::Bool => "bool",
            Self::Str => "str",
            Self::Void => "void",
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operator {
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    And,
    Or,
    Not,
}

impl Operator {
    pub fn is_comparison(self) -> bool {
        matches!(
            self,
            Self::Equal
                | Self::NotEqual
                | Self::Less
                | Self::LessEqual
                | Self::Greater
                | Self::GreaterEqual
        )
    }
}

#[derive(Debug)]
pub struct Program {
    pub result: Type,
    pub position: Position,
    pub script: bool,
    pub globals: Vec<Statement>,
    pub macros: Vec<Macro>,
    pub body: Vec<Statement>,
}

#[derive(Clone, Debug)]
pub struct Macro {
    pub name: String,
    pub parameter: String,
    pub body: Expression,
}

#[derive(Debug)]
pub struct Statement {
    pub position: Position,
    pub kind: StatementKind,
}

#[derive(Debug)]
pub enum StatementKind {
    Bind {
        name: String,
        declared: Type,
        mutable: bool,
        value: Expression,
    },
    Assign {
        name: String,
        value: Expression,
    },
    Output {
        value: Expression,
        newline: bool,
    },
    If {
        arms: Vec<(Expression, Vec<Statement>)>,
        alternative: Vec<Statement>,
    },
    While {
        condition: Expression,
        body: Vec<Statement>,
    },
    Return(Option<Expression>),
}

#[derive(Clone, Debug)]
pub struct Expression {
    pub position: Position,
    pub kind: ExpressionKind,
}

#[derive(Clone, Debug)]
pub enum ExpressionKind {
    Integer(u64),
    Boolean(bool),
    Text(String),
    Name(String),
    Unary(Operator, Box<Expression>),
    Binary(Box<Expression>, Operator, Box<Expression>),
    Call(String, Box<Expression>),
    Expansion {
        temporary: String,
        argument: Box<Expression>,
        body: Box<Expression>,
    },
}
