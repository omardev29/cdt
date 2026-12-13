use crate::{
    diagnostics::Position,
    ir::{Number, Operator, RangeMember, RangeSearch, Type},
};

#[derive(Debug, Clone)]
pub struct Program {
    pub result: Type,
    pub position: Position,
    pub script: bool,
    pub globals: Vec<Statement>,
    pub imports: Vec<Import>,
    pub using: Vec<(bool, Path)>,
    pub exported_values: std::collections::HashSet<String>,
    pub functions: Vec<Function>,
    pub enums: Vec<Enumeration>,
    pub macros: Vec<Macro>,
    pub body: Vec<Statement>,
}

#[derive(Clone, Debug)]
pub struct Macro {
    pub name: String,
    pub parameter: String,
    pub body: Expression,
}

#[derive(Debug, Clone)]
pub struct Statement {
    pub position: Position,
    pub kind: StatementKind,
}

#[derive(Debug, Clone)]
pub enum StatementKind {
    Bind {
        name: String,
        name_position: Position,
        declared: Option<Type>,
        mutable: bool,
        static_value: bool,
        value: Expression,
    },
    Assign {
        name: String,
        value: Expression,
    },
    AssignIndex {
        compound: Option<crate::ir::Operator>,
        owner: Expression,
        index: Expression,
        value: Expression,
    },
    Output {
        stream: crate::ir::OutputStream,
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
        pair: Option<PatternBinding>,
        name: String,
        name_position: Position,
        declared: Option<Type>,
        iterable: Expression,
        end: Option<Expression>,
        body: Vec<Statement>,
    },
    Return(Option<Expression>),
    Throw(Expression),
    Using(Path),
    Try(Vec<Statement>, Vec<Catch>),
    Match(Expression, Vec<MatchArm>),
    Break,
    Continue,
}

#[derive(Clone, Debug)]
pub struct Expression {
    pub position: Position,
    pub kind: ExpressionKind,
}

#[derive(Clone, Debug)]
pub enum ExpressionKind {
    Integer(u64),
    Float(String),
    Boolean(bool),
    Text(String),
    Name(String),
    Unary(Operator, Box<Expression>),
    Binary(Box<Expression>, Operator, Box<Expression>),
    Call(String, Vec<Argument>, Vec<Type>),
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
    TextView(Box<Expression>),
    Fixed(Vec<Expression>),
    Dictionary(Vec<(Expression, Expression)>),
    Collection(Box<Expression>, crate::ir::CollectionOp, Vec<Expression>),
    Split(Box<Expression>, Box<Expression>),
    TextAppend(Box<Expression>, Box<Expression>),
    Range(Vec<Expression>),
    RangeMember(Box<Expression>, RangeMember),
    RangeIndex(Box<Expression>, Box<Expression>),
    RangeSlice(Box<Expression>, [Option<Box<Expression>>; 3]),
    RangeSearch(Box<Expression>, RangeSearch, Box<Expression>),
}

#[derive(Debug, Clone)]
pub struct Function {
    pub exported: bool,
    pub aliases: Vec<String>,
    pub name: String,
    pub position: Position,
    pub parameters: Vec<Parameter>,
    pub generics: Vec<GenericParameter>,
    pub result: Type,
    pub body: Vec<Statement>,
}

#[derive(Debug, Clone)]
pub struct Parameter {
    pub name: String,
    pub position: Position,
    pub ty: Type,
    pub default: Option<Expression>,
    pub variadic: bool,
}

#[derive(Clone, Debug)]
pub struct Argument {
    pub name: Option<String>,
    pub value: Expression,
}

#[derive(Debug, Clone)]
pub struct Catch {
    pub name: String,
    pub position: Position,
    pub ty: Option<Type>,
    pub body: Vec<Statement>,
}

#[derive(Debug, Clone)]
pub struct MatchArm {
    pub position: Position,
    pub pattern: Pattern,
    pub guard: Option<Expression>,
    pub body: Vec<Statement>,
}

#[derive(Debug, Clone)]
pub enum Pattern {
    Wildcard,
    Binding(PatternBinding),
    Boolean(bool),
    Literal(Expression),
    Enum(String, Vec<Option<PatternBinding>>),
    Pair([PatternBinding; 2]),
    Tag(crate::ir::Tag, Option<PatternPayload>),
}

#[derive(Debug, Clone)]
pub struct PatternBinding {
    pub name: String,
    pub ty: Type,
    pub position: Position,
}

#[derive(Debug, Clone)]
pub struct Path {
    pub parts: Vec<String>,
    pub position: Position,
}

#[derive(Debug, Clone)]
pub struct Import {
    pub path: Path,
    pub alias: ImportAlias,
}

#[derive(Debug, Clone)]
pub enum ImportAlias {
    Default,
    Name(String),
    Star,
}

#[derive(Clone, Debug)]
pub enum PatternPayload {
    Binding(PatternBinding),
    Pair([PatternBinding; 2]),
}

#[derive(Debug, Clone)]
pub struct Enumeration {
    pub id: usize,
    pub name: String,
    pub position: Position,
    pub exported: bool,
    pub variants: Vec<(String, Vec<Parameter>)>,
}

impl Enumeration {
    pub fn constructor(&self, index: usize) -> String {
        format!("cdt_enum_{}_v{index}", self.id)
    }
}

#[derive(Debug, Clone)]
pub struct GenericParameter {
    pub name: String,
    pub position: Position,
    pub bounds: Vec<Bound>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bound {
    Numeric,
    Integral,
    Equatable,
}
