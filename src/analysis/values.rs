//! Inclusive intervals. Missing facts represent unknown values, never failure.
use super::*;
pub(super) type State = HashMap<String, Value>;
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Key {
    Int(i128),
    Bool(bool),
    Text(String),
}

#[derive(Clone, Debug, PartialEq, Default)]
pub(super) enum Value {
    #[default]
    Unknown,
    Int(i128, i128),
    Float(f64),
    Bool(bool),
    Text(String),
    Array(i128),
    Dict(std::collections::BTreeSet<Key>),
    Range(i128, i128, i128),
}
impl Value {
    pub fn int(x: i128) -> Self {
        Self::Int(x, x)
    }
    pub fn typed(t: Type) -> Self {
        match t {
            Type::Fixed(_, n) => Self::Array(n as i128),
            Type::Number(n) if !n.floating() => {
                let (lo, end) = n.bounds();
                Self::Int(lo, end - 1)
            }
            _ => Self::Unknown,
        }
    }
    pub fn number(&self) -> Option<i128> {
        match self {
            Self::Int(a, b) if a == b => Some(*a),
            _ => None,
        }
    }
    pub fn boolean(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            _ => None,
        }
    }
    pub fn key(&self) -> Option<Key> {
        match self {
            Self::Text(t) => Some(Key::Text(t.clone())),
            Self::Bool(b) => Some(Key::Bool(*b)),
            _ => self.number().map(Key::Int),
        }
    }
    pub fn literal(&self) -> Option<Literal> {
        match self {
            Self::Text(t) => Some(Literal::Text(t.clone())),
            Self::Bool(b) => Some(Literal::Boolean(*b)),
            Self::Float(f) => Some(Literal::Float(*f)),
            _ => self.number().map(Literal::Integer),
        }
    }
    pub fn length(&self) -> Option<i128> {
        match self {
            Self::Text(t) => Some(t.chars().count() as i128),
            Self::Array(n) => Some(*n),
            Self::Dict(keys) => Some(keys.len() as i128),
            Self::Range(a, b, s) if *s != 0 => {
                let distance = if *s > 0 { b - a } else { a - b };
                Some(if distance <= 0 {
                    0
                } else {
                    1 + (distance - 1) / s.abs()
                })
            }
            _ => None,
        }
    }
    pub fn join(&self, other: &Self) -> Self {
        match (self, other) {
            (Self::Int(a, b), Self::Int(c, d)) => Self::Int(*a.min(c), *b.max(d)),
            _ if self == other => self.clone(),
            _ => Self::Unknown,
        }
    }
}
impl From<Literal> for Value {
    fn from(l: Literal) -> Self {
        match l {
            Literal::Integer(n) => Self::int(n),
            Literal::Boolean(b) => Self::Bool(b),
            Literal::Text(t) => Self::Text(t),
            Literal::Float(f) => Self::Float(f),
        }
    }
}
pub(super) fn merge(a: &mut State, b: &State) {
    a.retain(|name, v| {
        if let Some(rhs) = b.get(name) {
            *v = v.join(rhs);
            !matches!(v, V::Unknown)
        } else {
            false
        }
    });
}

pub(super) fn refine(test: &Expr, yes: bool, state: &mut State) {
    use Op::*;
    match &test.kind {
        E::Load(name) if test.ty == Type::Bool => {
            state.insert(name.clone(), V::Bool(yes));
        }
        E::Unary(Not, v) => refine(v, !yes, state),
        E::Binary(l, op, r) if *op == And && yes || *op == Or && !yes => {
            refine(l, yes, state);
            refine(r, yes, state);
        }
        E::Binary(l, op, r) if op.is_comparison() => {
            let (name, t, n, op) = match (&l.kind, &r.kind) {
                (E::Load(name), E::Literal(Literal::Integer(n))) => (name, l.ty, *n, *op),
                (E::Literal(Literal::Integer(n)), E::Load(name)) => (
                    name,
                    r.ty,
                    *n,
                    match op {
                        Less => Greater,
                        LessEqual => GreaterEqual,
                        Greater => Less,
                        GreaterEqual => LessEqual,
                        x => *x,
                    },
                ),
                _ => return,
            };
            let V::Int(mut a, mut b) = state.get(name).cloned().unwrap_or_else(|| V::typed(t))
            else {
                return;
            };
            match (op, yes) {
                (Equal, true) | (NotEqual, false) => {
                    a = a.max(n);
                    b = b.min(n);
                }
                (Less, true) | (GreaterEqual, false) => b = b.min(n - 1),
                (Greater, true) | (LessEqual, false) => a = a.max(n + 1),
                (GreaterEqual, true) | (Less, false) => a = a.max(n),
                (LessEqual, true) | (Greater, false) => b = b.min(n),
                _ if a == n => a += 1,
                _ if b == n => b -= 1,
                _ => {}
            }
            if a <= b {
                state.insert(name.clone(), V::Int(a, b));
            }
        }
        _ => {}
    }
}
pub(super) fn interval(op: Op, a: i128, b: i128, c: i128, d: i128) -> V {
    use Op::*;
    match op {
        Less if b < c => V::Bool(true),
        Less if a >= d => V::Bool(false),
        Greater if a > d => V::Bool(true),
        Greater if b <= c => V::Bool(false),
        LessEqual if b <= c => V::Bool(true),
        LessEqual if a > d => V::Bool(false),
        GreaterEqual if a >= d => V::Bool(true),
        GreaterEqual if b < c => V::Bool(false),
        Equal | NotEqual if b < c || d < a => V::Bool(op == NotEqual),
        Add => V::Int(a + c, b + d),
        Subtract => V::Int(a - d, b - c),
        Multiply => {
            let p = [
                a.saturating_mul(c),
                a.saturating_mul(d),
                b.saturating_mul(c),
                b.saturating_mul(d),
            ];
            V::Int(*p.iter().min().unwrap(), *p.iter().max().unwrap())
        }
        _ => V::Unknown,
    }
}
