//! Typed, backend-independent representation of the checked C∆ program.

mod scalar;

pub use scalar::{Atom, Number, Operator, Type};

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
    pub functions: Vec<Function>,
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
        global: bool,
        shared: bool,
        value: Expression,
    },
    Assign {
        symbol: String,
        value: Expression,
    },
    AssignIndex {
        owner: Expression,
        index: Expression,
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
    Throw(Expression),
    Try(Vec<Statement>, Vec<Catch>),
    Match(Expression, Vec<MatchArm>),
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
    Global(String),
    Call {
        symbol: String,
        evaluated: Vec<(String, Expression)>,
        fixed: Vec<Expression>,
        variadic: Option<Vec<Expression>>,
    },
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
    OwnText(Box<Expression>),
    ShareText(Box<Expression>),
    TextView(Box<Expression>),
    ArrayView(Box<Expression>),
    Fixed(Vec<Expression>),
    Split(Box<Expression>, Box<Expression>, bool),
    TextAppend(Box<Expression>, Box<Expression>),
    Construct(Tag, Option<Box<Expression>>),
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

pub struct Function {
    pub symbol: String,
    pub result: Type,
    pub errors: Vec<Type>,
    pub position: Position,
    pub parameters: Vec<(String, Type)>,
    pub modes: Vec<UseMode>,
    pub return_origin: Option<usize>,
    pub variadic: bool,
    pub body: Vec<Statement>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum Tag {
    Some,
    None,
    Ok,
    Err,
}

impl Tag {
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "Some" => Self::Some,
            "None" => Self::None,
            "Ok" => Self::Ok,
            "Err" => Self::Err,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Some => "Some",
            Self::None => "None",
            Self::Ok => "Ok",
            Self::Err => "Err",
        }
    }
}

pub struct Catch {
    pub symbol: String,
    pub ty: Option<Type>,
    pub body: Vec<Statement>,
}

pub struct MatchArm {
    pub pattern: Pattern,
    pub guard: Option<Expression>,
    pub body: Vec<Statement>,
}

pub enum Pattern {
    Wildcard,
    Binding(String),
    Boolean(bool),
    Literal(Literal, Type),
    Pair([String; 2]),
    Tag(Tag, Option<PatternPayload>),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum UseMode {
    #[default]
    Read,
    Modify,
    Consume,
}

pub enum PatternPayload {
    Binding(String),
    Pair([String; 2]),
}
