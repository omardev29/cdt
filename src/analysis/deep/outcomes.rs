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
        if let E::Convert {
            value,
            checked: true,
            target,
        } = &inner.kind
        {
            return self.convert(p, value, *target, Some(other));
        }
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

impl Engine<'_> {
    // Exact conversion is distinct from arithmetic rounding. Check the
    // representable result in the target sort and propagate ConversionError
    // along the complementary path.
    pub(super) fn convert(
        &mut self,
        p: &mut Path,
        x: &Expr,
        target: ir::Number,
        mut exits: Option<&mut Vec<Path>>,
    ) -> Checked<Val> {
        let at = x.position;
        let v = self.scalar(p, x)?;
        let a = &v.code;
        let (mut value, valid) = if target.floating() {
            let spec = if target == ir::Number::F32 {
                "8 24"
            } else {
                "11 53"
            };
            let input = if v.width == 0 {
                format!("(to_real {a})")
            } else {
                a.clone()
            };
            let result = format!("((_ to_fp {spec}) RNE {input})");
            let mut fp = Term::fp(result.clone(), target.bits());
            let valid = if v.width == 0 {
                // All integers within the mantissa's consecutive range are
                // exact. Keep the original SSA value on the successful path
                // so a round trip needs no nonlinear float-to-real query.
                fp.exact_integer = Some(a.clone());
                let limit = 1i128 << target.precision();
                if v.lo >= -limit && v.hi <= limit {
                    let range = inside(a, -limit, limit);
                    self.goal(p, at, range, "exact integer conversion range", false)?;
                    "true".into()
                } else {
                    format!("(= (fp.to_real {result}) {input})")
                }
            } else {
                let origin = if v.width == 32 { "8 24" } else { "11 53" };
                format!("(or (fp.isNaN {a}) (fp.eq {a} ((_ to_fp {origin}) RNE {result})))")
            };
            (fp, valid)
        } else {
            let (lo, hi) = bounds(Type::Number(target), at)?;
            if v.width == 0 {
                (Term::raw(a.clone(), lo, hi), inside(a, lo, hi))
            } else if let Some(exact) = v.exact_integer {
                let valid = inside(&exact, lo, hi);
                (Term::raw(exact, lo, hi), valid)
            } else {
                let real = format!("(fp.to_real {a})");
                let n = format!("(to_int {real})");
                let valid = format!(
                    "(and (not (fp.isNaN {a})) (not (fp.isInfinite {a})) (is_int {real}) {})",
                    inside(&n, lo, hi)
                );
                (Term::raw(n, lo, hi), valid)
            }
        };
        if let Some(paths) = exits.as_mut() {
            let mut err = p.clone();
            err.thrown = Some((Type::ConversionError, Val::Unit));
            err.guards.push(format!("(not {valid})"));
            paths.push(err);
            p.guards.push(valid);
        } else {
            self.require(p, at, valid, false, "inexact implicit conversion")?;
        }
        self.validate(p, &mut value, at)?;
        Ok(Val::Scalar(value))
    }
}
