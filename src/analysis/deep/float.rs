//! IEEE binary32/64 with round-to-nearest, ties-to-even. Keep signed
//! zero and NaN comparison behavior in the FP sort, including branch guards.
use super::*;

pub(super) fn sort(width: u32) -> &'static str {
    if width == 32 {
        "(_ FloatingPoint 8 24)"
    } else {
        "(_ FloatingPoint 11 53)"
    }
}
impl Term {
    pub(super) fn fp(code: String, width: u32) -> Self {
        let mut v = Self::raw(code, 0, 1);
        v.width = width;
        v
    }
    pub(super) fn float(n: f64, ty: Type) -> Self {
        if ty == Type::Number(ir::Number::F32) {
            Self::fp(
                format!("((_ to_fp 8 24) #x{:08x})", (n as f32).to_bits()),
                32,
            )
        } else {
            Self::fp(format!("((_ to_fp 11 53) #x{:016x})", n.to_bits()), 64)
        }
    }
}

impl Engine<'_> {
    pub(super) fn fp_result(
        &mut self,
        p: &mut Path,
        at: Position,
        code: String,
        width: u32,
        real: Option<String>,
    ) -> Checked<Term> {
        self.require(
            p,
            at,
            format!("(not (or (fp.isNaN {code}) (fp.isInfinite {code})))"),
            false,
            "non-finite floating result (NaN or infinity)",
        )?;
        if self.exact_float
            && let Some(real) = real
        {
            self.require(
                p,
                at,
                format!("(= (fp.to_real {code}) {real})"),
                false,
                "floating result loses precision",
            )?;
        }
        Ok(Term::fp(code, width))
    }
    pub(super) fn fp_binary(
        &mut self,
        p: &mut Path,
        at: Position,
        l: &Term,
        op: Op,
        r: &Term,
    ) -> Checked<Term> {
        use Op::*;
        let (a, b) = (&l.code, &r.code);
        if l.width != r.width {
            return Err(unsupported(at, "mixed floating formats or floating power"));
        }
        let (inst, real) = match op {
            Add => ("add", "+"),
            Subtract => ("sub", "-"),
            Multiply => ("mul", "*"),
            Divide => ("div", "/"),
            Remainder => {
                // Rust uses a quotient truncated toward zero. SMT fp.rem
                // uses the nearest integer quotient. Correct an opposite-sign
                // nonzero remainder by adding one divisor with the input sign.
                let code = format!(
                    "(let ((r (fp.rem {a} {b}))) (ite (or (fp.isZero r) (= (fp.isNegative r) (fp.isNegative {a}))) r (fp.add RNE r (ite (fp.isNegative {a}) (fp.neg (fp.abs {b})) (fp.abs {b})))))"
                );
                return self.fp_result(p, at, code, l.width, None);
            }
            Equal | NotEqual | Greater | GreaterEqual | Less | LessEqual => {
                let cmp = match op {
                    Equal | NotEqual => "eq",
                    Greater => "gt",
                    GreaterEqual => "geq",
                    Less => "lt",
                    _ => "leq",
                };
                let test = format!("(fp.{cmp} {a} {b})");
                return Ok(Term::bool(
                    if op == NotEqual {
                        format!("(not {test})")
                    } else {
                        test
                    },
                    None,
                ));
            }
            _ => return Err(unsupported(at, "floating exponentiation")),
        };
        let code = format!("(fp.{inst} RNE {a} {b})");
        if self.exact_float {
            self.require(
                p,
                at,
                format!("(and (not (fp.isInfinite {a})) (not (fp.isInfinite {b})))"),
                false,
                "infinite operand in exact arithmetic",
            )?;
        }
        self.fp_result(
            p,
            at,
            code,
            l.width,
            Some(format!("({real} (fp.to_real {a}) (fp.to_real {b}))")),
        )
    }
    pub(super) fn fp_native(
        &mut self,
        p: &mut Path,
        at: Position,
        t: Term,
        op: Native,
    ) -> Checked<Term> {
        let a = &t.code;
        let code = match op {
            Native::Sqrt => format!("(fp.sqrt RNE {a})"),
            Native::Round => format!("(fp.roundToIntegral RNA {a})"),
            Native::Trunc => format!("(fp.roundToIntegral RTZ {a})"),
            Native::Abs => format!("(fp.abs {a})"),
            _ => return Err(unsupported(at, "floating native operation")),
        };
        let out = self.fp_result(p, at, code, t.width, None)?;
        if self.exact_float && op == Native::Sqrt {
            self.require(
                p,
                at,
                format!(
                    "(= (* (fp.to_real {0}) (fp.to_real {0})) (fp.to_real {a}))",
                    out.code
                ),
                false,
                "inexact square root",
            )?;
        }
        Ok(out)
    }
}
