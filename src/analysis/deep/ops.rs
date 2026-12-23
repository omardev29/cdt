use super::*;

impl Engine<'_> {
    pub(super) fn scalar(&mut self, p: &mut Path, x: &Expr) -> Checked<Term> {
        let Val::Scalar(t) = self.eval(p, x)? else {
            if !self.ultra && p.failed.is_some() {
                return Ok(Term::int(0));
            }
            return Err(unsupported(x.position, "a non-scalar expression"));
        };
        Ok(t)
    }
    // Keep exact SMT formulas separate from abstract values. A bad inferred
    // singleton, bound or bit mask must fail its own proof obligation.
    pub(super) fn validate(&mut self, p: &Path, t: &mut Term, at: Position) -> Checked<()> {
        if t.code.len() > 128 {
            let alias = format!("v{}", self.fresh);
            self.fresh += 1;
            self.solver.declarations.push_str(&format!(
                "(define-fun {alias} () {} {})\n",
                if t.width != 0 {
                    float::sort(t.width)
                } else if t.boolean {
                    "Bool"
                } else {
                    "Int"
                },
                t.code
            ));
            t.code = alias;
        }
        if self.solver.declarations.len() > 4_000_000 {
            return Err(unsupported(at, "symbolic term budget"));
        }
        if !self.ultra || t.width != 0 {
            return Ok(());
        }
        let cond = if t.boolean {
            let Some(b) = t.truth() else { return Ok(()) };
            format!("(= {} {b})", t.code)
        } else {
            inside(&t.code, t.lo, t.hi)
        };
        self.goal(
            p,
            at,
            cond,
            "abstract value disagrees with exact arithmetic",
            false,
        )?;
        if !t.boolean && t.known().is_none() && (t.ones | t.zeros) != 0 {
            self.goal(
                p,
                at,
                format!(
                    "(= (bvand ((_ int2bv 64) {}) (_ bv{} 64)) (_ bv{} 64))",
                    t.code,
                    t.ones | t.zeros,
                    t.ones
                ),
                "known bit mask",
                false,
            )?;
        }
        Ok(())
    }
    pub(super) fn checked(
        &mut self,
        p: &mut Path,
        at: Position,
        t: &mut Term,
        ty: Type,
    ) -> Checked<()> {
        let (lo, hi) = bounds(ty, at)?;
        self.require(
            p,
            at,
            inside(&t.code, lo, hi),
            t.hi < lo || t.lo > hi,
            "integer overflow",
        )?;
        if p.failed.is_some() {
            *t = Term::int(0);
        }
        if p.failed.is_none() {
            t.lo = t.lo.max(lo);
            t.hi = t.hi.min(hi);
        }
        Ok(())
    }
    pub(super) fn binary(
        &mut self,
        p: &mut Path,
        x: &Expr,
        a: &Expr,
        op: Op,
        b: &Expr,
    ) -> Checked<Term> {
        use Op::*;
        let l = self.scalar(p, a)?;
        let at = x.position;
        if matches!(op, And | Or | Nor) {
            let take = op == And;
            if l.truth() == Some(!take) {
                return Ok(Term::bool((op == Or).to_string(), Some(op == Or)));
            }
            let mut arm = p.clone();
            arm.assume(&l, take);
            let r = self.scalar(&mut arm, b)?;
            if l.truth().is_some() {
                p.failed = arm.failed;
            }
            p.exact &= arm.exact;
            let known = if r.truth() == Some(!take) {
                Some(op == Or)
            } else if l.truth().is_some() {
                r.truth().map(|v| if op == Nor { !v } else { v })
            } else {
                None
            };
            let code = match op {
                And => format!("(and {} {})", l.code, r.code),
                Or => format!("(or {} {})", l.code, r.code),
                _ => format!("(not (or {} {}))", l.code, r.code),
            };
            return Ok(Term::bool(code, known));
        }
        let r = self.scalar(p, b)?;
        if l.width != 0 || r.width != 0 {
            // Exact binary reciprocals avoid building an SMT division circuit.
            // There is still just one IEEE rounding operation, including for
            // subnormal results. Do not apply to decimal reciprocals.
            if op == Divide
                && let E::Literal(Literal::Float(d)) = b.kind
            {
                let d = if l.width == 32 {
                    f64::from(d as f32)
                } else {
                    d
                };
                let inv = 1.0 / d;
                if d.is_normal()
                    && d.to_bits() & ((1u64 << 52) - 1) == 0
                    && inv.is_normal()
                    && (l.width == 64 || f64::from(inv as f32) == inv)
                {
                    return self.fp_binary(p, at, &l, Multiply, &Term::float(inv, b.ty));
                }
            }
            if op == Power
                && l.width != 0
                && r.width == 0
                && let Some(mut k) = r.known().filter(|n| (0..=64).contains(n))
            {
                let mut factor = l;
                let mut result = Term::float(1.0, x.ty);
                while k > 0 {
                    if k & 1 != 0 {
                        result = self.fp_binary(p, at, &result, Multiply, &factor)?;
                        self.validate(p, &mut result, at)?;
                    }
                    k >>= 1;
                    if k > 0 {
                        factor = self.fp_binary(p, at, &factor, Multiply, &factor)?;
                        self.validate(p, &mut factor, at)?;
                    }
                }
                return Ok(result);
            }
            return self.fp_binary(p, at, &l, op, &r);
        }
        let (u, v) = (&l.code, &r.code);
        if matches!(
            op,
            Equal | NotEqual | Less | LessEqual | Greater | GreaterEqual | Xor | Xnor
        ) {
            let op = match op {
                Xor => NotEqual,
                Xnor => Equal,
                o => o,
            };
            let sign = match op {
                Equal => "=",
                NotEqual => "distinct",
                Less => "<",
                LessEqual => "<=",
                Greater => ">",
                _ => ">=",
            };
            let mut t = Term::bool(format!("({sign} {u} {v})"), l.relation(&r, op, &p.facts));
            if matches!(op, Equal | NotEqual)
                && let (Some(a), Some(b)) = (&l.linear, &r.linear)
            {
                t.equation = a.plus(b, -1).map(|d| (op == Equal, d));
            }
            return Ok(t);
        }
        let n =
            x.ty.number()
                .filter(|n| !n.floating())
                .ok_or_else(|| unsupported(at, "non-integral arithmetic"))?;
        let code = match op {
            Add => format!("(+ {u} {v})"),
            Subtract => format!("(- {u} {v})"),
            Multiply => format!("(* {u} {v})"),
            Divide | Remainder => {
                self.require(
                    p,
                    at,
                    format!("(distinct {v} 0)"),
                    r.known() == Some(0),
                    "integer divisor is zero",
                )?;
                let q = format!(
                    "(let ((q (div (abs {u}) (abs {v})))) (ite (= (< {u} 0) (< {v} 0)) q (- q)))"
                );
                if op == Divide {
                    q
                } else {
                    format!("(- {u} (* {v} {q}))")
                }
            }
            Power if self.ultra && r.known().is_none_or(|k| k > 64) => {
                self.require(
                    p,
                    at,
                    format!("(>= {v} 0)"),
                    false,
                    "negative power exponent",
                )?;
                // For any integer with magnitude >= 2, exponent >= 64
                // overflows every supported integer type.
                self.require(
                    p,
                    at,
                    format!("(or (< {v} 64) (<= (abs {u}) 1))"),
                    false,
                    "integer overflow in dynamic power",
                )?;
                let mut out =
                    format!("(ite (>= {v} 64) (ite (= {u} 0) 0 (ite (= (mod {v} 2) 0) 1 {u})) ");
                for k in 0..64 {
                    let value = if k == 0 {
                        "1".into()
                    } else if k == 1 {
                        u.clone()
                    } else {
                        format!("(* {})", vec![u.as_str(); k].join(" "))
                    };
                    out.push_str(&format!("(ite (= {v} {k}) {value} "));
                }
                out.push_str("0");
                out.push_str(&")".repeat(65));
                out
            }
            Power => {
                let k = r
                    .known()
                    .filter(|k| (0..=64).contains(k))
                    .ok_or_else(|| unsupported(at, "a nonconstant or large exponent"))?;
                if k == 0 {
                    "1".into()
                } else {
                    format!("(* {})", vec![u.as_str(); k as usize].join(" "))
                }
            }
            ShiftLeft | ShiftRight | BitAnd | BitOr | BitXor => {
                let w = n.bits();
                if op.is_shift() {
                    self.require(
                        p,
                        at,
                        inside(v, 0, w as i128 - 1),
                        r.hi < 0 || r.lo >= w as i128,
                        "invalid shift distance",
                    )?;
                }
                let sign = match op {
                    ShiftLeft => "bvshl",
                    ShiftRight if n.signed() => "bvashr",
                    ShiftRight => "bvlshr",
                    BitAnd => "bvand",
                    BitOr => "bvor",
                    _ => "bvxor",
                };
                let raw = format!("(bv2int ({sign} ((_ int2bv {w}) {u}) ((_ int2bv {w}) {v})))");
                if n.signed() {
                    format!(
                        "(let ((i {raw})) (ite (>= i {}) (- i {}) i))",
                        1u128 << (w - 1),
                        1u128 << w
                    )
                } else {
                    raw
                }
            }
            _ => return Err(unsupported(at, "this binary operator")),
        };
        let mut t = l.combine(&r, op, code, n, &p.facts);
        if op == Divide && l.known() == Some(n.bounds().0) && r.known() == Some(-1) && n.signed() {
            t.lo = n.bounds().1;
            t.hi = t.lo;
        }
        self.checked(p, at, &mut t, x.ty)?;
        Ok(t)
    }
}
