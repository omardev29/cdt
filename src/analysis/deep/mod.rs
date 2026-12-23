//! Path-sensitive execution over typed IR. Advanced mode uses abstract facts
//! and concrete replay. Ultra additionally discharges independent SMT obligations.
use super::*;
use domain::{Linear, Term, num};
use solver::{Goal, Solver};
mod calls;
mod domain;
mod expr;
mod float;
mod flow;
mod loops;
mod memory;
mod objects;
mod ops;
mod outcomes;
mod solver;
mod table;

#[derive(Clone, Copy, PartialEq, Default)]
pub enum Level {
    #[default]
    Base,
    Deep,
    Ultra,
}

#[derive(Clone, Debug)]
enum Val {
    Scalar(Term),
    Table(Vec<(Term, Term)>),
    Object(usize, HashMap<String, Val>),
    Null,
    Worker(Box<Val>),
    Array(Vec<Term>),
    Matrix(Vec<Vec<Term>>),
    Nodes(Vec<Val>),
    Variant(usize, usize, Vec<Val>),
    Buffer(String, Term, Type),
    Dict(std::collections::BTreeMap<values::Key, Term>),
    Range(Box<(Term, Term, Term)>),
    Text,
    Unit,
}
#[derive(Clone, Default)]
struct Path {
    env: HashMap<String, Val>,
    guards: Vec<String>,
    facts: Vec<Linear>,
    returned: Option<Val>,
    thrown: Option<(Type, Val)>,
    failed: Option<(Position, String)>,
    // False when a path contains symbolic nondeterminism, so a replay
    // must not claim that a particular argument tuple suffices.
    exact: bool,
}
impl Path {
    fn guard(&self) -> String {
        if self.guards.is_empty() {
            "true".into()
        } else {
            format!("(and {})", self.guards.join(" "))
        }
    }
    fn assume(&mut self, t: &Term, yes: bool) {
        self.guards.push(if yes {
            t.code.clone()
        } else {
            format!("(not {})", t.code)
        });
        if let Some((positive, e)) = &t.equation
            && yes == *positive
        {
            self.facts.push(e.clone());
        }
    }
}
type Checked<T> = Result<T, Diagnostic>;
fn unsupported(at: Position, what: &str) -> Diagnostic {
    Diagnostic::new(
        at,
        format!("-fanalyze-ultra cannot prove safety and termination for {what}"),
    )
    .with_help("isolate the operation or use -fanalyze for partial analysis")
}
struct Engine<'a> {
    classes: &'a [ir::Class],
    functions: HashMap<&'a str, &'a ir::Function>,
    ultra: bool,
    exact_float: bool,
    solver: Solver,
    fresh: usize,
    samples: Vec<i128>,
    steps: usize,
    stack: Vec<(&'a str, Vec<Val>)>,
    summaries: HashMap<String, Val>,
    root: bool,
}
fn bounds(t: Type, at: Position) -> Checked<(i128, i128)> {
    if let Some(n) = t.number().filter(|n| !n.floating()) {
        let (a, b) = n.bounds();
        Ok((a, b - 1))
    } else {
        Err(unsupported(at, "this scalar type"))
    }
}
fn inside(code: &str, lo: i128, hi: i128) -> String {
    format!("(and (<= {} {code}) (<= {code} {}))", num(lo), num(hi))
}
impl<'a> Engine<'a> {
    fn fresh_term(&mut self, t: Type, at: Position) -> Checked<Term> {
        let id = format!("x{}", self.fresh);
        self.fresh += 1;
        if t == Type::Bool {
            self.solver
                .declarations
                .push_str(&format!("(declare-const {id} Bool)\n"));
            return Ok(Term::bool(id, None));
        }
        if self.ultra
            && let Some(n) = t.number().filter(|n| n.floating())
        {
            self.solver
                .declarations
                .push_str(&format!("(declare-const {id} {})\n", float::sort(n.bits())));
            return Ok(Term::fp(id, n.bits()));
        }
        let (lo, hi) = bounds(t, at)?;
        self.solver.declarations.push_str(&format!(
            "(declare-const {id} Int)\n(assert {})\n",
            inside(&id, lo, hi)
        ));
        Ok(Term::input(id, lo, hi))
    }
    fn goal(
        &mut self,
        p: &Path,
        at: Position,
        predicate: String,
        msg: &str,
        feasible: bool,
    ) -> Checked<()> {
        if !self.ultra {
            return Ok(());
        }
        let formula = if feasible {
            p.guard()
        } else {
            format!("(and {} (not {predicate}))", p.guard())
        };
        self.solver.bytes += formula.len();
        if self.solver.goals.len() >= 4096 || self.solver.bytes > 8_000_000 {
            return Err(unsupported(
                at,
                "the proof budget (4096 obligations or 8 MB)",
            ));
        }
        self.solver.goals.push(Goal {
            at,
            formula,
            message: msg.into(),
            feasible,
        });
        Ok(())
    }
    fn require(
        &mut self,
        p: &mut Path,
        at: Position,
        cond: String,
        impossible: bool,
        msg: &str,
    ) -> Checked<()> {
        self.goal(p, at, cond.clone(), msg, false)?;
        if self.ultra {
            p.guards.push(cond);
        } else if impossible && p.failed.is_none() {
            p.failed = Some((at, msg.into()));
        }
        Ok(())
    }
    fn tick(&mut self, at: Position) -> Checked<()> {
        self.steps += 1;
        if self.steps > 30000 {
            return Err(unsupported(at, "analysis expansion limit"));
        }
        Ok(())
    }
    fn root_paths(
        &mut self,
        f: Option<&'a ir::Function>,
        body: &[Statement],
        args: Vec<Val>,
    ) -> Checked<Vec<Path>> {
        let mut p = Path {
            exact: true,
            ..Default::default()
        };
        self.root = true;
        self.stack.clear();
        self.steps = 0;
        if let Some(f) = f {
            self.accept(f)?;
            for ((name, _), v) in f.parameters.iter().zip(&args) {
                p.env.insert(name.clone(), v.clone());
            }
            self.stack.push((&f.symbol, args));
        }
        self.block(body, vec![p])
    }
    fn accept(&self, f: &ir::Function) -> Checked<()> {
        if f.asynchronous && !self.ultra
            || f.variadic
            || f.captures != 0
            || (!self.ultra && !f.errors.is_empty())
            || f.modes.contains(&UseMode::Modify)
        {
            return Err(unsupported(
                f.position,
                "variadic, capturing or mutable functions",
            ));
        }
        Ok(())
    }
    fn inputs(&mut self, f: &ir::Function) -> Checked<Vec<Val>> {
        f.parameters
            .iter()
            .map(|(_, ty)| match ty {
                Type::Class(_) | Type::ClassRef(..) if self.ultra => Ok(Val::Null),
                Type::Array(item) | Type::Slice(item)
                    if item.ty() == Type::Bool
                        || item.ty().number().is_some_and(|n| !n.floating()) =>
                {
                    let mut size = self.fresh_term(Type::INT, f.position)?;
                    size.lo = 0;
                    let id = format!("buf{}", self.fresh);
                    self.fresh += 1;
                    let sort = if item.ty() == Type::Bool {
                        "Bool"
                    } else {
                        "Int"
                    };
                    self.solver.declarations.push_str(&format!(
                        "(assert (>= {} 0))\n(declare-const {id} (Array Int {sort}))\n",
                        size.code
                    ));
                    Ok(Val::Buffer(id, size, item.ty()))
                }
                Type::Fixed(item, len) if *len <= 256 => Ok(Val::Array(
                    (0..*len)
                        .map(|_| self.fresh_term(item.ty(), f.position))
                        .collect::<Checked<_>>()?,
                )),
                _ => Ok(Val::Scalar(self.fresh_term(*ty, f.position)?)),
            })
            .collect()
    }
}
pub fn analyze(
    p: &ir::Program,
    level: Level,
    flags: &Warnings,
    exact_float: bool,
) -> (Vec<Diagnostic>, Vec<Diagnostic>) {
    let mut report = Report::new(flags);
    let mut engine = Engine {
        classes: &p.classes,
        functions: p.functions.iter().map(|f| (f.symbol.as_str(), f)).collect(),
        ultra: level == Level::Ultra,
        exact_float,
        solver: Solver::default(),
        fresh: 0,
        samples: vec![],
        steps: 0,
        stack: vec![],
        summaries: HashMap::new(),
        root: false,
    };
    let at = p
        .body
        .first()
        .map(|s| s.position)
        .or_else(|| p.functions.first().map(|f| f.position))
        .unwrap_or(Position { line: 1, column: 1 });
    if engine.ultra && (!p.globals.is_empty() || p.cli_app.is_some()) {
        report
            .errors
            .push(unsupported(at, "module state or CLI dispatch"));
        return (report.errors, report.warnings);
    }
    for f in p.functions.iter().map(Some).chain([None]) {
        engine.samples.clear();
        let body = f.map_or(&p.body, |f| &f.body);
        let paths = match f {
            Some(f) => engine.roots(f),
            None => engine.root_paths(None, body, vec![]),
        };
        match paths {
            Err(e) if engine.ultra => {
                report.errors.push(e);
                break;
            }
            Ok(paths)
                if !engine.ultra
                    && !paths.is_empty()
                    && paths.iter().all(|p| p.failed.is_some()) =>
            {
                let (pos, msg) = paths[0].failed.as_ref().unwrap();
                report.errors.push(
                    Diagnostic::new(*pos, format!("inevitable failure: {msg}")).with_help(
                        "all analyzed paths fail; guard the operation or handle a checked result",
                    ),
                );
            }
            _ => {}
        }
        if !engine.ultra
            && let Some(f) = f
        {
            engine.replay(f, &mut report);
        }
    }
    if engine.ultra
        && report.errors.is_empty()
        && let Err(d) = engine.solver.check(at)
    {
        report.errors.push(d);
    }
    (report.errors, report.warnings)
}

#[test]
#[ignore = "requires Z3 4.8.12"]
fn solver_catches_corrupt_abstract_transfer() {
    let at = Position { line: 1, column: 1 };
    let mut engine = Engine {
        classes: &[],
        functions: HashMap::new(),
        ultra: true,
        exact_float: false,
        solver: Solver::default(),
        fresh: 0,
        samples: vec![],
        steps: 0,
        stack: vec![],
        summaries: HashMap::new(),
        root: false,
    };
    let mut wrong = Term::raw("(+ 1 1)".into(), 3, 3);
    engine.validate(&Path::default(), &mut wrong, at).unwrap();
    let err = engine.solver.check(at).unwrap_err();
    assert!(err.message.contains("abstract value disagrees"));
}
