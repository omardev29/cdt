use super::{Checked, Env, Proof, sort, unsupported};
use crate::ir::{CallMode, Expression, ExpressionKind as E, Literal, Native, Operator as Op};

impl Proof<'_> {
    pub(super) fn expr(&mut self, value: &Expression, env: &Env, guard: &str) -> Checked<String> {
        let at = value.position;
        let fail = || unsupported(at);
        self.steps += 1;
        if self.steps > 16384 || guard.len() > 65536 {
            return Err(fail());
        }
        sort(value.ty, at, self.program)?;
        let out = match &value.kind {
            E::Literal(Literal::Integer(n)) => {
                self.hints.insert(n.unsigned_abs());
                format!("({n} : Int)")
            }
            E::Literal(Literal::Boolean(b)) => b.to_string(),
            E::Load(name) => env.get(name).cloned().ok_or_else(fail)?,
            E::Field(base, field) => format!("({}).{field}", self.expr(base, env, guard)?),
            E::Assemble(id, fields) => {
                let mut values = vec![];
                for (field, x) in fields {
                    values.push(format!("{field} := {}", self.expr(x, env, guard)?));
                }
                format!("({{ {} }} : Record{id})", values.join(", "))
            }
            E::Native(Native::ContractSnapshot, args, _) => self.expr(&args[0], env, guard)?,
            E::Call {
                mode: CallMode::Sync,
                symbol,
                evaluated,
                fixed,
                variadic: None,
            } => {
                let mut locals = env.clone();
                for (name, arg) in evaluated {
                    let val = self.expr(arg, &locals, guard)?;
                    locals.insert(name.clone(), val);
                }
                let args = fixed
                    .iter()
                    .map(|a| self.expr(a, &locals, guard))
                    .collect::<Checked<Vec<_>>>()?;
                let f = self
                    .program
                    .functions
                    .iter()
                    .find(|f| &f.symbol == symbol)
                    .ok_or_else(fail)?;
                self.apply(f, args, guard)?
            }
            E::Select { condition, yes, no } => {
                let test = self.expr(condition, env, guard)?;
                let a = self.expr(yes, env, &format!("{guard}({test} = true) → "))?;
                let b = self.expr(no, env, &format!("{guard}({test} = false) → "))?;
                format!("(if {test} then {a} else {b})")
            }
            E::Unary(op, x) => {
                let x = self.expr(x, env, guard)?;
                match op {
                    Op::Not => format!("(!{x})"),
                    Op::Add => x,
                    Op::Subtract => {
                        let out = format!("(-{x})");
                        self.goal(guard, format!("InI64 {out}"));
                        out
                    }
                    _ => return Err(fail()),
                }
            }
            E::Binary(left, op, right) => {
                let a = self.expr(left, env, guard)?;
                let rhs_guard = match op {
                    Op::And => format!("{guard}({a} = true) → "),
                    Op::Or => format!("{guard}({a} = false) → "),
                    _ => guard.to_string(),
                };
                let b = self.expr(right, env, &rhs_guard)?;
                let sign = match op {
                    Op::Add => "+",
                    Op::Subtract => "-",
                    Op::Multiply => "*",
                    Op::And => "&&",
                    Op::Or => "||",
                    Op::Equal => "=",
                    Op::NotEqual => "≠",
                    Op::Less => "<",
                    Op::LessEqual => "≤",
                    Op::Greater => ">",
                    Op::GreaterEqual => "≥",
                    _ => return Err(fail()),
                };
                let out = format!("({a} {sign} {b})");
                if *op == Op::Multiply && !self.products.contains(&(a.clone(), b.clone())) {
                    self.products.push((a, b));
                }
                if op.is_comparison() {
                    format!("(decide {out})")
                } else {
                    if matches!(op, Op::Add | Op::Subtract | Op::Multiply) {
                        self.goal(guard, format!("InI64 {out}"));
                    }
                    out
                }
            }
            _ => return Err(fail()),
        };
        if out.len() > 65536 {
            return Err(fail());
        }
        Ok(out)
    }
}
