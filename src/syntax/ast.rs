use crate::{
    diagnostics::Position,
    ir::{Number, Operator, RangeMember, RangeSearch, Type},
};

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
        name: String,
        name_position: Position,
        declared: Option<Type>,
        iterable: Expression,
        end: Option<Expression>,
        body: Vec<Statement>,
    },
    Return(Option<Expression>),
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
    Call(String, Vec<Expression>),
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
