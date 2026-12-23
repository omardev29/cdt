//! Concrete interpretation of isolated workers. A clock contains exactly
//! the observable predecessors of the lane's next write.
mod graph;
mod replay;
use crate::ir::{
    CallMode, Expression, ExpressionKind as E, Literal, Native, Operator as O, OutputStream,
    Program, Statement, StatementKind as S, Type, UseMode,
};
use graph::Graph;
use std::collections::BTreeMap;
type Checked<T> = Result<T, String>;
#[derive(Clone, Debug, PartialEq)]
enum Value {
    Int(i64),
    Bool(bool),
    Text(String),
    Array(Vec<Value>),
    Unit,
    Handle(usize),
}
impl Value {
    fn number(&self) -> Checked<i64> {
        if let Self::Int(x) = self {
            Ok(*x)
        } else {
            Err("expected int".into())
        }
    }
    fn truth(&self) -> Checked<bool> {
        if let Self::Bool(b) = self {
            Ok(*b)
        } else {
            Err("expected bool".into())
        }
    }
    fn display(&self) -> Checked<String> {
        Ok(match self {
            Self::Int(x) => x.to_string(),
            Self::Bool(b) => b.to_string(),
            Self::Text(t) => t.clone(),
            _ => return Err("unsupported write".into()),
        })
    }
}
#[derive(Default)]
struct Lane {
    vars: BTreeMap<String, Value>,
    clock: u64,
    jobs: Vec<Option<(u64, Value)>>,
}
impl Lane {
    fn join(&mut self, i: usize) -> Checked<Value> {
        let (deps, v) = self
            .jobs
            .get_mut(i)
            .and_then(Option::take)
            .ok_or("unknown or consumed worker")?;
        self.clock |= deps;
        Ok(v)
    }
}
#[derive(Default)]
pub struct Schedule {
    graph: Graph,
    exit: Option<Value>,
    steps: usize,
    workers: usize,
}
impl Schedule {
    pub fn build(p: &Program) -> Checked<Self> {
        if !p.globals.is_empty() || p.cli_app.is_some() {
            return Err("module state or CLI input".into());
        }
        let mut model = Self::default();
        model.exit = model
            .block(p, &p.body, &mut Lane::default(), 0)?
            .filter(|v| *v != Value::Unit);
        Ok(model)
    }
    pub fn validate(&self, p: &Program) -> Checked<()> {
        let after = Self::build(p)?;
        if self.exit != after.exit {
            return Err("changed entry return value".into());
        }
        let n = self.graph.includes(&after.graph)?;
        eprintln!(
            "cdt: checked IR interleavings: {} workers, {} writes, {n} reachable comparison states",
            self.workers,
            self.graph.0.len()
        );
        Ok(())
    }
    fn tick(&mut self, d: usize) -> Checked<()> {
        self.steps += 1;
        if d > 48 || self.steps > 4096 {
            return Err("schedule depth or step bound exceeded".into());
        }
        Ok(())
    }
    fn block(
        &mut self,
        p: &Program,
        body: &[Statement],
        l: &mut Lane,
        d: usize,
    ) -> Checked<Option<Value>> {
        let start = l.jobs.len();
        let mut ret = None;
        for s in body {
            self.tick(d)?;
            match &s.kind {
                S::Bind { symbol, value, .. } | S::Assign { symbol, value } => {
                    let v = self.eval(p, value, l, d + 1)?;
                    if matches!(v, Value::Handle(_))
                        && !matches!(&s.kind,S::Bind{..} if matches!(value.kind,E::Call{mode:CallMode::Spawn,..}))
                    {
                        return Err("worker handle reassignment".into());
                    }
                    l.vars.insert(symbol.clone(), v);
                }
                S::AssignIndex {
                    owner,
                    index,
                    value,
                    previous: None,
                } => {
                    let E::Load(name) = &owner.kind else {
                        return Err("unsupported write target".into());
                    };
                    let i = usize::try_from(self.eval(p, index, l, d + 1)?.number()?)
                        .map_err(|_| "negative index")?;
                    let v = self.eval(p, value, l, d + 1)?;
                    let Some(Value::Array(xs)) = l.vars.get_mut(name) else {
                        return Err("expected array".into());
                    };
                    *xs.get_mut(i).ok_or("invalid index")? = v;
                }
                S::Discard(x) => {
                    if let Value::Handle(i) = self.eval(p, x, l, d + 1)? {
                        l.join(i)?;
                    }
                }
                S::Return(x) => {
                    ret = Some(if let Some(e) = x {
                        self.eval(p, e, l, d + 1)?
                    } else {
                        Value::Unit
                    })
                }
                S::If { arms, alternative } => {
                    let mut branch = alternative;
                    for (test, arm) in arms {
                        if self.eval(p, test, l, d + 1)?.truth()? {
                            branch = arm;
                            break;
                        }
                    }
                    ret = self.block(p, branch, l, d + 1)?;
                }
                S::For {
                    symbol,
                    iterable,
                    end: Some(end),
                    body,
                    pair: None,
                } => {
                    let a = self.eval(p, iterable, l, d + 1)?.number()?;
                    let b = self.eval(p, end, l, d + 1)?.number()?;
                    for i in a..b {
                        self.tick(d)?;
                        l.vars.insert(symbol.clone(), Value::Int(i));
                        ret = self.block(p, body, l, d + 1)?;
                        if ret.is_some() {
                            break;
                        }
                    }
                }
                S::While { condition, body } => {
                    while self.eval(p, condition, l, d + 1)?.truth()? {
                        ret = self.block(p, body, l, d + 1)?;
                        if ret.is_some() {
                            break;
                        }
                    }
                }
                _ => return Err("unsupported schedule statement".into()),
            }
            if ret.is_some() {
                break;
            }
        }
        for job in l.jobs.drain(start..).flatten() {
            l.clock |= job.0;
        }
        Ok(ret)
    }
    fn eval(&mut self, p: &Program, e: &Expression, l: &mut Lane, d: usize) -> Checked<Value> {
        self.tick(d)?;
        Ok(match &e.kind {
            E::Literal(Literal::Integer(n)) if e.ty == Type::INT => {
                Value::Int((*n).try_into().map_err(|_| "integer range")?)
            }
            E::Literal(Literal::Boolean(b)) => Value::Bool(*b),
            E::Literal(Literal::Text(t)) => Value::Text(t.clone()),
            E::Load(s) => l.vars.get(s).ok_or("unknown local")?.clone(),
            E::Array(xs) | E::Fixed(xs)
                if xs.iter().all(|x| matches!(x.ty, Type::INT | Type::Bool)) =>
            {
                Value::Array(
                    xs.iter()
                        .map(|x| self.eval(p, x, l, d + 1))
                        .collect::<Checked<_>>()?,
                )
            }
            E::RangeIndex(a, i) | E::ProvenIndex(a, i) => {
                let Value::Array(xs) = self.eval(p, a, l, d + 1)? else {
                    return Err("expected array".into());
                };
                let index = usize::try_from(self.eval(p, i, l, d + 1)?.number()?)
                    .map_err(|_| "negative index")?;
                xs.get(index).ok_or("invalid index")?.clone()
            }
            E::Native(
                Native::ContractRequires | Native::ContractEnsures | Native::ContractInvariant,
                args,
                _,
            ) => {
                if !self.eval(p, &args[0], l, d + 1)?.truth()? {
                    return Err("contract failed".into());
                }
                Value::Unit
            }
            E::Unary(op, x) => {
                let a = self.eval(p, x, l, d + 1)?;
                match op {
                    O::Not => Value::Bool(!a.truth()?),
                    O::Subtract => {
                        Value::Int(a.number()?.checked_neg().ok_or("negation overflow")?)
                    }
                    _ => return Err("unsupported unary".into()),
                }
            }
            E::Binary(a, op, b) => {
                let x = self.eval(p, a, l, d + 1)?;
                if *op == O::And && !x.truth()? {
                    return Ok(Value::Bool(false));
                }
                if *op == O::Or && x.truth()? {
                    return Ok(Value::Bool(true));
                }
                let y = self.eval(p, b, l, d + 1)?;
                if matches!(op, O::And | O::Or) {
                    return Ok(Value::Bool(y.truth()?));
                }
                let (x, y) = (x.number()?, y.number()?);
                Value::Int(
                    match op {
                        O::Add => x.checked_add(y),
                        O::Subtract => x.checked_sub(y),
                        O::Multiply => x.checked_mul(y),
                        O::Divide => x.checked_div(y),
                        O::Remainder if y == -1 => Some(0),
                        O::Remainder => x.checked_rem(y),
                        O::Equal => return Ok(Value::Bool(x == y)),
                        O::NotEqual => return Ok(Value::Bool(x != y)),
                        O::Less => return Ok(Value::Bool(x < y)),
                        O::LessEqual => return Ok(Value::Bool(x <= y)),
                        O::Greater => return Ok(Value::Bool(x > y)),
                        O::GreaterEqual => return Ok(Value::Bool(x >= y)),
                        _ => return Err("unsupported arithmetic".into()),
                    }
                    .ok_or("invalid arithmetic")?,
                )
            }
            E::Select { condition, yes, no } => {
                let test = self.eval(p, condition, l, d + 1)?.truth()?;
                self.eval(p, if test { yes } else { no }, l, d + 1)?
            }
            E::Native(Native::ThreadJoin, args, _) => {
                let Value::Handle(i) = self.eval(p, &args[0], l, d + 1)? else {
                    return Err("join without worker".into());
                };
                l.join(i)?
            }
            E::Native(op @ (Native::Print | Native::Println), args, stream) if args.len() == 1 => {
                let text = self.eval(p, &args[0], l, d + 1)?.display()?;
                let fd = if matches!(stream, OutputStream::Stdout) {
                    1
                } else {
                    2
                };
                self.graph.push(
                    &mut l.clock,
                    format!("{fd}:{}:{text}", *op == Native::Println),
                )?;
                Value::Unit
            }
            E::Call {
                symbol,
                evaluated,
                fixed,
                variadic: None,
                mode: mode @ (CallMode::Sync | CallMode::Spawn),
            } => {
                let f = p
                    .functions
                    .iter()
                    .find(|f| &f.symbol == symbol)
                    .ok_or("unknown worker")?;
                if !f.errors.is_empty()
                    || f.captures != 0
                    || f.modes.contains(&UseMode::Modify)
                    || f.parameters.len() != fixed.len()
                {
                    return Err("non-isolated worker".into());
                }
                for (s, arg) in evaluated {
                    let v = self.eval(p, arg, l, d + 1)?;
                    l.vars.insert(s.clone(), v);
                }
                let mut child = Lane::default();
                for ((s, _), arg) in f.parameters.iter().zip(fixed) {
                    let v = self.eval(p, arg, l, d + 1)?;
                    if matches!(v, Value::Handle(_)) {
                        return Err("worker transfer".into());
                    }
                    child.vars.insert(s.clone(), v);
                }
                child.clock = l.clock;
                let v = self
                    .block(p, &f.body, &mut child, d + 1)?
                    .unwrap_or(Value::Unit);
                if matches!(v, Value::Handle(_)) {
                    return Err("escaping worker".into());
                }
                if *mode == CallMode::Spawn {
                    self.workers += 1;
                    if self.workers > 32 {
                        return Err("worker bound exceeded".into());
                    }
                    l.jobs.push(Some((child.clock, v)));
                    Value::Handle(l.jobs.len() - 1)
                } else {
                    l.clock = child.clock;
                    v
                }
            }
            _ => return Err("unmodeled input, effect or expression".into()),
        })
    }
}

impl Schedule {
    pub fn lean(&self, p: &Program) -> Checked<Option<String>> {
        if self.workers == 0 || self.graph.0.is_empty() {
            return Ok(None);
        }
        let post = Self::build(p)?;
        self.graph.includes(&post.graph)?;
        let events = |g: &Graph| {
            g.0.iter()
                .enumerate()
                .map(|(i, (deps, label))| {
                    let keys = (0..i)
                        .filter(|k| deps & (1u64 << k) != 0)
                        .collect::<Vec<_>>();
                    // Hex is injective on UTF-8 bytes and needs no Lean escaping.
                    let bytes = label
                        .as_bytes()
                        .iter()
                        .map(|b| format!("{b:02x}"))
                        .collect::<String>();
                    format!("⟨{i},{keys:?},\"{bytes}\"⟩")
                })
                .collect::<Vec<_>>()
                .join(",\n")
        };
        Ok(Some(format!(
            "
def beforeEvents : List Event := [{}]
def afterEvents : List Event := [{}]
set_option maxHeartbeats 4000000 in
theorem schedules (t : List String) : Trace afterEvents [] t → Trace beforeEvents [] t :=
  refine beforeEvents afterEvents (by decide) (by decide) [] t
",
            events(&self.graph),
            events(&post.graph)
        )))
    }
}
