//! Typed, backend-independent representation of the checked C∆ program.

mod scalar;

pub use scalar::{Number, Operator, Type};

#[derive(Clone, Copy, Debug)]
pub enum RangeMember {
    Start,
    Stop,
    Step,
    Length,
}

#[derive(Clone, Copy, Debug)]
pub enum RangeSearch {
    Count,
    Index,
}

use crate::diagnostics::Position;

pub struct Program {
    pub result: Type,
    pub globals: Vec<Statement>,
    pub body: Vec<Statement>,
}

pub struct Statement {
    pub position: Position,
    pub kind: StatementKind,
}

pub enum StatementKind {
    Bind {
        symbol: String,
        mutable: bool,
        value: Expression,
    },
    Assign {
        symbol: String,
        value: Expression,
    },
    Output {
        value: Expression,
        newline: bool,
    },
    Discard(Expression),
    If {
        arms: Vec<(Expression, Vec<Statement>)>,
        alternative: Vec<Statement>,
    },
    While {
        condition: Expression,
        body: Vec<Statement>,
    },
    For {
        symbol: String,
        iterable: Expression,
        end: Option<Expression>,
        body: Vec<Statement>,
    },
    Return(Option<Expression>),
    Break,
    Continue,
}

#[derive(Clone)]
pub struct Expression {
    pub position: Position,
    pub ty: Type,
    pub kind: ExpressionKind,
}

#[derive(Clone)]
pub enum Literal {
    Integer(i128),
    Float(f64),
    Boolean(bool),
    Text(String),
}

#[derive(Clone)]
pub enum ExpressionKind {
    Literal(Literal),
    Load(String),
    Unary(Operator, Box<Expression>),
    Binary(Box<Expression>, Operator, Box<Expression>),
    Scoped {
        temporary: String,
        argument: Box<Expression>,
        body: Box<Expression>,
    },
    Select {
        condition: Box<Expression>,
        yes: Box<Expression>,
        no: Box<Expression>,
    },
    Convert {
        value: Box<Expression>,
        target: Number,
        checked: bool,
    },
    Propagate(Box<Expression>),
    Range(Vec<Expression>),
    RangeMember(Box<Expression>, RangeMember),
    RangeIndex(Box<Expression>, Box<Expression>),
    RangeSlice(Box<Expression>, [Option<Box<Expression>>; 3]),
    RangeSearch(Box<Expression>, RangeSearch, Box<Expression>),
}

impl Expression {
    pub fn new(position: Position, ty: Type, kind: ExpressionKind) -> Self {
        Self { position, ty, kind }
    }

    pub fn literal(position: Position, ty: Type, value: Literal) -> Self {
        Self::new(position, ty, ExpressionKind::Literal(value))
    }
}
