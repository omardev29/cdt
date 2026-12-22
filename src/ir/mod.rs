//! Typed, backend-independent representation of the checked C∆ program.

mod native;
mod scalar;
pub use native::{Native, StdError};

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
    /// Source reads replaced by literal values during type checking.
    pub folded_reads: std::collections::HashSet<String>,
    pub result: Type,
    pub globals: Vec<Statement>,
    pub functions: Vec<Function>,
    pub enums: Vec<Enumeration>,
    pub classes: Vec<Class>,
    pub body: Vec<Statement>,
    pub cli_app: Option<CliApp>,
}

#[derive(Clone)]
pub struct CliApp {
    pub commands: Vec<CliCommand>,
}

#[derive(Clone)]
pub struct CliCommand {
    pub name: String,
    pub help: String,
    pub symbol: String,
    pub result: Type,
    pub parameters: Vec<CliParameter>,
}

#[derive(Clone)]
pub struct CliParameter {
    pub name: String,
    pub ty: Type,
    pub scalar: Type,
    pub choices: Vec<String>,
    pub default: Option<Literal>,
    pub short: Option<char>,
    pub help: String,
    pub env: String,
}

impl CliParameter {
    pub fn repeat(&self) -> bool {
        matches!(self.ty, Type::Array(_))
    }

    pub fn option(&self) -> bool {
        self.default.is_some() || self.repeat() || matches!(self.ty, Type::Option(_))
    }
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
    Declare {
        symbol: String,
        ty: Type,
    },
    PutField(Expression, Expression),
    AssignIndex {
        previous: Option<String>,
        owner: Expression,
        index: Expression,
        value: Expression,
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
        pair: Option<String>,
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
    Field(Box<Expression>, String),
    Assemble(usize, Vec<(String, Expression)>),
    Null,
    BorrowClass(Box<Expression>),
    RefPresent(Box<Expression>),
    SameRef(Box<Expression>, Box<Expression>),
    DynIs(Box<Expression>, usize),
    DynReceiver(Box<Expression>, usize),
    RefValue(Box<Expression>),
    Global(String),
    Call {
        mode: CallMode,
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
    Native(Native, Vec<Expression>, OutputStream),
    Foreign {
        path: String,
        args: Vec<Expression>,
        modes: Vec<(Type, UseMode)>,
        map_error: bool,
    },
    Interpolate(Vec<Expression>),
    OwnText(Box<Expression>),
    ShareText(Box<Expression>),
    TextView(Box<Expression>),
    ArrayView(Box<Expression>),
    Fixed(Vec<Expression>),
    Array(Vec<Expression>),
    Dictionary(Vec<(Expression, Expression)>),
    Collection(Box<Expression>, CollectionOp, Vec<Expression>),
    PackVariant(Box<Expression>),
    EnumValue(usize, usize, Vec<Expression>),
    Split(Box<Expression>, Box<Expression>, bool),
    TextAppend(Box<Expression>, Box<Expression>),
    Construct(Tag, Option<Box<Expression>>),
    Range(Vec<Expression>),
    RangeMember(Box<Expression>, RangeMember),
    RangeIndex(Box<Expression>, Box<Expression>),
    ProvenIndex(Box<Expression>, Box<Expression>),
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

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CallMode {
    Sync,
    Await,
    Run,
    Spawn,
}

pub struct Function {
    pub asynchronous: bool,
    pub symbol: String,
    pub result: Type,
    pub errors: Vec<Type>,
    pub position: Position,
    pub parameters: Vec<(String, Type)>,
    pub modes: Vec<UseMode>,
    pub captures: usize,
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

pub fn match_moves(ty: Type, arms: &[MatchArm]) -> bool {
    if ty == Type::Variant {
        arms.iter().any(|arm| match arm.pattern {
            Pattern::Binding(_) => true,
            Pattern::Variant(payload, _) => payload.linear(),
            _ => false,
        })
    } else {
        ty.linear()
    }
}

pub enum Pattern {
    Wildcard,
    Binding(String),
    Boolean(bool),
    Literal(Literal, Type),
    Variant(Type, String),
    Enum(usize, usize, Vec<Option<String>>),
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

#[derive(Clone, Copy, Debug)]
pub enum OutputStream {
    Stdout,
    Stderr,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CollectionOp {
    Get,
    Push,
    Pop,
    Reserve,
    Insert,
    Remove,
    Keys,
    Values,
    Items,
}

impl CollectionOp {
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "get" => Self::Get,
            "push" => Self::Push,
            "pop" => Self::Pop,
            "reserve" => Self::Reserve,
            "insert" => Self::Insert,
            "remove" => Self::Remove,
            "keys" => Self::Keys,
            "values" => Self::Values,
            "items" => Self::Items,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Get => "get",
            Self::Push => "push",
            Self::Pop => "pop",
            Self::Reserve => "reserve",
            Self::Insert => "insert",
            Self::Remove => "remove",
            Self::Keys => "keys",
            Self::Values => "values",
            Self::Items => "items",
        }
    }

    pub fn mutates(self) -> bool {
        matches!(
            self,
            Self::Push | Self::Pop | Self::Reserve | Self::Insert | Self::Remove
        )
    }

    pub fn consumes_argument(self, index: usize) -> bool {
        matches!(self, Self::Push) || (self == Self::Insert && index <= 1)
    }
}

pub struct Enumeration {
    pub id: usize,
    pub variants: Vec<Vec<Type>>,
}

pub struct Class {
    pub id: usize,
    pub concrete: Vec<usize>,
    pub fields: Vec<(String, Type)>,
}
