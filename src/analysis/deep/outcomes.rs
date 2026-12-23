use super::*;

impl Engine<'_> {
    // Model both outcomes of recoverable checked arithmetic. The failure
    // path unwinds immediately to the closest matching catch.
    pub(super) fn propagated(
        &mut self,
        p: &mut Path,
        x: &Expr,
        other: &mut Vec<Path>,
    ) -> Checked<Val> {
        let E::Propagate(inner) = &x.kind else {
            return self.eval(p, x);
        };
        let E::Native(op @ (Native::CheckedAdd | Native::CheckedMul | Native::CheckedDiv), args, _) =
            &inner.kind
        else {
            return self.eval(p, x);
        };
        let a = self.scalar(p, &args[0])?.code;
        let b = self.scalar(p, &args[1])?.code;
        let (lo, hi) = bounds(x.ty, x.position)?;
        let value = match op {
            Native::CheckedAdd => format!("(+ {a} {b})"),
            Native::CheckedMul => format!("(* {a} {b})"),
            _ => format!(
                "(let ((q (div (abs {a}) (abs {b})))) (ite (= (< {a} 0) (< {b} 0)) q (- q)))"
            ),
        };
        let mut ok = inside(&value, lo, hi);
        if *op == Native::CheckedDiv {
            ok = format!("(and (distinct {b} 0) {ok})");
        }
        let mut failed = p.clone();
        failed.guards.push(format!("(not {ok})"));
        failed.thrown = Some((Type::StdError(ir::StdError::Math), Val::Unit));
        other.push(failed);
        p.guards.push(ok);
        let mut term = Term::raw(value, lo, hi);
        self.validate(p, &mut term, x.position)?;
        Ok(Val::Scalar(term))
    }
}
