use crate::ir::{
    Expression, ExpressionKind, Literal, Number, Operator, RangeMember, RangeSearch, Type, UseMode,
};

use super::Emitter;

impl Emitter<'_> {
    pub fn expression(&mut self, expression: &Expression) -> String {
        match &expression.kind {
            ExpressionKind::Field(owner, field) => format!("({}).{field}", self.expression(owner)),
            ExpressionKind::Assemble(id, fields) => {
                let fields = fields
                    .iter()
                    .map(|(field, value)| format!("{field}: {}", self.expression(value)))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("CdtClass{id} {{ {fields} }}")
            }
            ExpressionKind::DynIs(owner, id) => {
                let Type::ClassRef(base, true, false) = owner.ty else {
                    unreachable!()
                };
                format!(
                    "matches!({}, CdtDyn{base}::V{id}(_))",
                    self.expression(owner)
                )
            }
            ExpressionKind::DynReceiver(owner, id) => {
                let Type::ClassRef(base, true, false) = owner.ty else {
                    unreachable!()
                };
                format!(
                    "(*match {} {{ CdtDyn{base}::V{id}(value) => value, #[allow(unreachable_patterns)] _ => unreachable!() }})",
                    self.expression(owner)
                )
            }
            ExpressionKind::Null => "None".into(),
            ExpressionKind::BorrowClass(value) => {
                let source = self.expression(value);
                let Type::ClassRef(id, dynamic, nullable) = expression.ty else {
                    unreachable!()
                };
                let source = if dynamic {
                    let Type::Class(concrete) = value.ty else {
                        unreachable!()
                    };
                    format!("CdtDyn{id}::V{concrete}(&({source}))")
                } else {
                    format!("&({source})")
                };
                if nullable {
                    format!("Some({source})")
                } else {
                    source
                }
            }
            ExpressionKind::SameRef(left, right) => {
                let Type::ClassRef(_, dynamic, nullable) = left.ty else {
                    unreachable!()
                };
                let equal = if dynamic {
                    "a.identity() == b.identity()"
                } else {
                    "std::ptr::eq(a, b)"
                };
                let left = self.expression(left);
                let right = self.expression(right);
                if nullable {
                    format!(
                        "match ({left}, {right}) {{ (Some(a), Some(b)) => {equal}, (None, None) => true, _ => false }}"
                    )
                } else {
                    format!("{{ let a = {left}; let b = {right}; {equal} }}")
                }
            }
            ExpressionKind::RefPresent(value) => format!("({}).is_some()", self.expression(value)),
            ExpressionKind::RefValue(value) => {
                let source = self.expression(value);
                if matches!(value.ty, Type::ClassRef(_, _, true)) {
                    format!("({source}).expect(\"checked non-null reference\")")
                } else {
                    format!("(*({source}))")
                }
            }

            ExpressionKind::Literal(literal) => literal_rust(literal, expression.ty),
            ExpressionKind::Foreign {
                path,
                args,
                modes,
                map_error,
            } => {
                let arguments = args
                    .iter()
                    .zip(modes)
                    .map(|(value, &(expected, mode))| {
                        let expression = self.expression(value);
                        if expected == Type::Str && value.ty == Type::String {
                            format!("({expression}).as_str()")
                        } else if matches!(expected, Type::Slice(_))
                            && !matches!(value.ty, Type::Slice(_))
                        {
                            format!("&({expression})[..]")
                        } else if mode == UseMode::Modify {
                            format!("&mut ({expression})")
                        } else if mode == UseMode::Read && value.ty.owned() {
                            format!("&({expression})")
                        } else {
                            expression
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                if let Some(binding) = path.strip_prefix("crate::cdt_native::") {
                    self.native_calls.insert(binding.to_owned());
                }
                let call = format!("{path}({arguments})");
                if *map_error {
                    self.foreign_error = true;
                    format!(
                        "({call}).map_err(|_| CdtForeignError({:?}))",
                        format!("foreign call failed: {}", path.replace("r#", ""))
                    )
                } else {
                    call
                }
            }
            ExpressionKind::Native(op, values, stream) => {
                self.library(*op, values, *stream, expression.ty)
            }
            ExpressionKind::Interpolate(values) => self.interpolate(values),
            ExpressionKind::Load(name) => {
                if self
                    .parameter_modes
                    .get(name)
                    .is_some_and(|mode| *mode != UseMode::Consume)
                {
                    format!("(*v_{name})")
                } else {
                    format!("v_{name}")
                }
            }
            ExpressionKind::OwnText(value) => format!("String::from({})", self.expression(value)),
            ExpressionKind::ShareText(value) => {
                format!("std::rc::Rc::clone(&{})", self.expression(value))
            }
            ExpressionKind::TextView(value) => format!("({}).as_str()", self.expression(value)),
            ExpressionKind::ArrayView(value) => format!("(&({})[..])", self.expression(value)),
            ExpressionKind::Array(items) => {
                let items = items
                    .iter()
                    .map(|item| self.expression(item))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("vec![{items}]")
            }
            ExpressionKind::EnumValue(id, variant, fields) => {
                let fields = fields
                    .iter()
                    .map(|field| self.expression(field))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("CdtEnum{id}::V{variant}({fields})")
            }
            ExpressionKind::Dictionary(pairs) => self.dictionary(pairs),
            ExpressionKind::Collection(owner, op, args) => self.collection(owner, *op, args),
            ExpressionKind::PackVariant(value) => format!(
                "(Box::new({}) as Box<dyn std::any::Any>)",
                self.expression(value)
            ),
            ExpressionKind::Fixed(items) => {
                let items = items
                    .iter()
                    .map(|item| self.expression(item))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("[{items}]")
            }
            ExpressionKind::Split(owner, cut, writable) => {
                let owner = self.expression(owner);
                let cut = self.expression(cut);
                let method = if *writable {
                    "split_at_mut_checked"
                } else {
                    "split_at_checked"
                };
                format!(
                    "{{ let cdt_cut = usize::try_from({cut}).unwrap_or(usize::MAX); ({owner}).{method}(cdt_cut).ok_or(\"split position is outside the array or slice\") }}"
                )
            }
            ExpressionKind::TextAppend(owner, suffix) => {
                let owner = self.expression(owner);
                let suffix = self.expression(suffix);
                format!("({owner}).push_str({suffix})")
            }
            ExpressionKind::Global(name) => {
                if self.mutable_globals.contains(name) {
                    return format!("(*{})", self.global_lock(name));
                }
                self.fatal = true;
                format!(
                    "(*g_{name}.get().unwrap_or_else(|| cdt_fatal(\"module value read before initialization\")))"
                )
            }
            ExpressionKind::Call {
                mode: call_mode,
                symbol,
                evaluated,
                fixed,
                variadic,
            } => {
                let mut expression = String::from("{ ");
                for (temporary, value) in evaluated {
                    let parameter = fixed.iter().position(|saved| matches!(&saved.kind, ExpressionKind::Load(name) if name == temporary));
                    let mode = parameter.map_or(UseMode::Read, |parameter| {
                        self.function_modes[symbol][parameter]
                    });
                    let spawned = *call_mode == crate::ir::CallMode::Spawn;
                    let prefix = match (value.ty, mode) {
                        _ if spawned => "",
                        (ty, UseMode::Read) if ty.owned() => "&",
                        (_, UseMode::Modify) => "&mut ",
                        _ => "",
                    };
                    let mutable = if spawned && value.ty.owned() && mode == UseMode::Modify {
                        "mut "
                    } else {
                        ""
                    };
                    expression.push_str(&format!(
                        "let {mutable}v_{temporary} = {prefix}({}); ",
                        self.expression(value)
                    ));
                }
                let mut arguments: Vec<_> = fixed
                    .iter()
                    .enumerate()
                    .map(|(index, arg)| {
                        let expression = self.expression(arg);
                        if *call_mode == crate::ir::CallMode::Spawn && arg.ty.owned() {
                            return match self.function_modes[symbol][index] {
                                UseMode::Read => format!("&({expression})"),
                                UseMode::Modify => format!("&mut ({expression})"),
                                UseMode::Consume => expression,
                            };
                        }
                        expression
                    })
                    .collect();
                if let Some(tail) = variadic {
                    let tail = tail
                        .iter()
                        .map(|arg| self.expression(arg))
                        .collect::<Vec<_>>()
                        .join(", ");
                    arguments.push(format!("&[{tail}]"));
                }
                let call = format!("{symbol}({})", arguments.join(", "));
                let call = match call_mode {
                    crate::ir::CallMode::Sync => self.propagating(&call, None),
                    crate::ir::CallMode::Await => self.propagating(&format!("{call}.await"), None),
                    crate::ir::CallMode::Run => {
                        self.std_modules.insert("task");
                        self.propagating(&format!("cdelta_std::task::run({call})"), None)
                    }
                    crate::ir::CallMode::Spawn => {
                        self.std_modules.insert("thread");
                        self.fatal = true;
                        format!(
                            r#"cdelta_std::thread::spawn(move || {call}).unwrap_or_else(|_| cdt_fatal("could not start native thread"))"#
                        )
                    }
                };
                expression.push_str(&format!("{call} }}"));
                expression
            }
            ExpressionKind::Unary(operator, operand) => self.unary(*operator, operand),
            ExpressionKind::Binary(left, operator, right) => self.binary(left, *operator, right),
            ExpressionKind::Range(arguments) => {
                let arguments: Vec<_> = arguments.iter().map(|arg| self.expression(arg)).collect();
                let (start, stop, step) = match arguments.as_slice() {
                    [stop] => ("0", stop.as_str(), "1"),
                    [start, stop] => (start.as_str(), stop.as_str(), "1"),
                    [start, stop, step] => (start.as_str(), stop.as_str(), step.as_str()),
                    _ => unreachable!("checked range arity"),
                };
                self.fatal = true;
                self.std_modules.insert("range");
                format!(
                    "cdelta_std::range::Range::new({start}, {stop}, {step}).unwrap_or_else(|| cdt_fatal(\"range() step cannot be zero\"))"
                )
            }
            ExpressionKind::RangeMember(value, member) => {
                if matches!(value.ty, Type::String | Type::Str) {
                    return format!(
                        "({}).as_bytes().iter().filter(|byte| **byte & 0xc0 != 0x80).count() as i64",
                        self.expression(value)
                    );
                }
                let value = self.expression(value);
                let member = match member {
                    RangeMember::Start => "start",
                    RangeMember::Stop => "stop",
                    RangeMember::Step => "step",
                    RangeMember::Length => {
                        self.fatal = true;
                        return format!(
                            "i64::try_from(({value}).len()).unwrap_or_else(|_| cdt_fatal(\"range length does not fit in int\"))"
                        );
                    }
                };
                format!("({value}).{member}()")
            }
            ExpressionKind::ProvenIndex(owner, index) => {
                let owner = self.expression(owner);
                let index = self.expression(index);
                format!("({owner})[({index}) as usize]")
            }
            ExpressionKind::RangeIndex(value, index) => {
                if let ExpressionKind::RangeIndex(outer, row) = &value.kind
                    && matches!(value.ty, Type::Array(_))
                {
                    self.fatal = true;
                    let a = self.expression(outer);
                    let i = self.expression(row);
                    let j = self.expression(index);
                    return format!(
                        "*({a}).get(usize::try_from({i}).unwrap_or(usize::MAX)).unwrap_or_else(|| cdt_fatal(\"array row out of bounds\")).get(usize::try_from({j}).unwrap_or(usize::MAX)).unwrap_or_else(|| cdt_fatal(\"array column out of bounds\"))"
                    );
                }
                if matches!(
                    value.ty,
                    Type::Dictionary(..)
                        | Type::Array(_)
                        | Type::Fixed(..)
                        | Type::Slice(_)
                        | Type::WritableSlice(_)
                ) {
                    return self.collection_index(value, index, expression.ty);
                }
                let value = self.expression(value);
                let index = self.expression(index);
                self.checked(&value, "get", &index, "range index is out of bounds")
            }
            ExpressionKind::RangeSlice(value, bounds) => {
                let value = self.expression(value);
                let [start, stop, step] = bounds.each_ref().map(|bound| match bound {
                    Some(bound) => format!("Some({})", self.expression(bound)),
                    None => "None".into(),
                });
                self.fatal = true;
                format!(
                    "({value}).slice({start}, {stop}, {step}).unwrap_or_else(|error| cdt_fatal(error.message()))"
                )
            }
            ExpressionKind::RangeSearch(value, method, argument) => {
                let value = self.expression(value);
                let argument = self.expression(argument);
                match method {
                    RangeSearch::Count => format!("i64::from(({value}).contains({argument}))"),
                    RangeSearch::Index => {
                        self.fatal = true;
                        format!(
                            "i64::try_from(({value}).index({argument}).unwrap_or_else(|| cdt_fatal(\"value is not in the range\"))).unwrap_or_else(|_| cdt_fatal(\"range index does not fit in int\"))"
                        )
                    }
                }
            }
            ExpressionKind::Scoped {
                temporary,
                argument,
                body,
            } => {
                let argument = self.expression(argument);
                let body = self.expression(body);
                format!("{{ let v_{temporary} = {argument}; {body} }}")
            }
            ExpressionKind::Select { condition, yes, no } => {
                let condition = self.expression(condition);
                let yes = self.expression(yes);
                let no = self.expression(no);
                format!("(if {condition} {{ {yes} }} else {{ {no} }})")
            }
            ExpressionKind::Convert {
                value,
                target,
                checked,
            } => {
                let origin = value.ty.number().unwrap();
                let value = self.expression(value);
                if *checked {
                    conversion(&value, origin, *target)
                } else {
                    format!("(({value}) as {})", target.rust())
                }
            }
            ExpressionKind::Construct(tag, payload) => {
                if *tag == crate::ir::Tag::None {
                    return "None".into();
                }
                let payload = payload
                    .as_ref()
                    .map_or_else(|| "()".into(), |value| self.expression(value));
                format!("{}({payload})", tag.name())
            }
            ExpressionKind::Propagate(value) => {
                let error = match value.ty {
                    Type::Conversion(_) => Type::ConversionError,
                    Type::Result(_, err) => err.ty(),
                    Type::SplitResult(..) => Type::BoundsError,
                    _ => unreachable!("checked Result propagation"),
                };
                let value = self.expression(value);
                self.propagating(&value, Some(error))
            }
        }
    }

    fn unary(&mut self, operator: Operator, operand: &Expression) -> String {
        let number = operand.ty.number();
        let value = self.expression(operand);
        match operator {
            Operator::Add => value,
            Operator::Not | Operator::Complement => format!("!({value})"),
            Operator::Subtract if number.is_some_and(Number::floating) => format!("-({value})"),
            Operator::Subtract if self.verification => format!(
                "(match ({value}).checked_neg() {{ Some(n)=>n, None=>panic!(\"integer overflow\") }})"
            ),
            Operator::Subtract => {
                self.fatal = true;
                format!(
                    "({value}).checked_neg().unwrap_or_else(|| cdt_fatal(\"integer overflow\"))"
                )
            }
            _ => unreachable!("invalid unary operator"),
        }
    }

    fn binary(&mut self, left: &Expression, operator: Operator, right: &Expression) -> String {
        use Operator::*;
        let number = left.ty.number();
        if matches!(operator, In | NotIn) && matches!(right.ty, Type::Dictionary(..)) {
            let key = self.collection_key(left);
            let right = self.expression(right);
            let negate = if operator == NotIn { "!" } else { "" };
            return format!("{{ let cdt_key = {key}; {negate}({right}).contains(cdt_key) }}");
        }
        let right_number = right.ty.number();
        let left = self.expression(left);
        let right = self.expression(right);
        let float = number.is_some_and(Number::floating);

        let symbol = match operator {
            In | NotIn => {
                let negate = if operator == NotIn { "!" } else { "" };
                return format!(
                    "{{ let cdt_item = {left}; {negate}({right}).contains(cdt_item) }}"
                );
            }
            Equal | Xnor => "==",
            NotEqual | Xor => "!=",
            Less => "<",
            LessEqual => "<=",
            Greater => ">",
            GreaterEqual => ">=",
            And => "&&",
            Or | Nor => "||",
            BitAnd => "&",
            BitOr => "|",
            BitXor => "^",
            Add if float => "+",
            Subtract if float => "-",
            Multiply if float => "*",
            Divide if float => "/",
            Remainder if float && self.runtime.minimal() => {
                self.std_modules.insert("libm");
                let method = if number == Some(Number::F32) {
                    "fmodf"
                } else {
                    "fmod"
                };
                return format!("::libm::{method}({left}, {right})");
            }
            Remainder if float => "%",
            Add => return self.checked(&left, "checked_add", &right, "integer overflow"),
            Subtract => return self.checked(&left, "checked_sub", &right, "integer overflow"),
            Multiply => return self.checked(&left, "checked_mul", &right, "integer overflow"),
            Divide => {
                return self.checked(&left, "checked_div", &right, "invalid integer division");
            }
            Remainder => {
                self.fatal = true;
                let unit_case = if number.unwrap().signed() {
                    "if cdt_r == -1 { 0 } else "
                } else {
                    ""
                };
                return format!(
                    "{{ let cdt_l = {left}; let cdt_r = {right}; {unit_case}{{ cdt_l.checked_rem(cdt_r).unwrap_or_else(|| cdt_fatal(\"integer divisor is zero\")) }} }}"
                );
            }
            ShiftLeft | ShiftRight => {
                self.fatal = true;
                let direction = if operator == ShiftLeft {
                    "checked_shl"
                } else {
                    "checked_shr"
                };
                return format!(
                    "({left}).{direction}(u32::try_from({right}).ok().unwrap_or(u32::MAX)).unwrap_or_else(|| cdt_fatal(\"shift distance is outside the integer width\"))"
                );
            }
            Power => {
                self.fatal = true;
                let exponent = right_number.unwrap();
                if self.runtime.minimal() && exponent.floating() {
                    self.std_modules.insert("libm");
                }
                return power(
                    &left,
                    &right,
                    number.unwrap(),
                    exponent,
                    self.runtime.minimal(),
                );
            }
            _ => unreachable!("invalid binary operator"),
        };
        let negation = if operator == Nor { "!" } else { "" };
        format!("{negation}(({left}) {symbol} ({right}))")
    }

    fn checked(&mut self, left: &str, method: &str, right: &str, failure: &str) -> String {
        if self.verification {
            return format!(
                "(match ({left}).{method}({right}) {{ Some(n)=>n, None=>panic!({failure:?}) }})"
            );
        }
        self.fatal = true;
        format!("({left}).{method}({right}).unwrap_or_else(|| cdt_fatal({failure:?}))")
    }
}

pub(super) fn literal_rust(literal: &Literal, ty: Type) -> String {
    match literal {
        Literal::Integer(value) => format!("{value}_{}", ty.number().unwrap().rust()),
        Literal::Float(value) if ty == Type::Number(Number::F32) => {
            format!("f32::from_bits({}_u32)", (*value as f32).to_bits())
        }
        Literal::Float(value) => format!("f64::from_bits({}_u64)", value.to_bits()),
        Literal::Boolean(value) => value.to_string(),
        Literal::Text(value) => format!("{value:?}"),
    }
}

fn power(left: &str, right: &str, number: Number, exponent: Number, minimal: bool) -> String {
    let ty = number.rust();
    if exponent.floating() {
        let wider = if number == Number::F64 || exponent == Number::F64 {
            "f64"
        } else {
            "f32"
        };
        let calculate = if minimal {
            let method = if wider == "f32" { "powf" } else { "pow" };
            format!("::libm::{method}(cdt_l as {wider}, cdt_r as {wider})")
        } else {
            format!("(cdt_l as {wider}).powf(cdt_r as {wider})")
        };
        return format!(
            "{{ let cdt_l = {left}; let cdt_r = {right}; if cdt_r.is_nan() || cdt_r < 0.0 {{ cdt_fatal(\"invalid power exponent\") }} {calculate} as {ty} }}"
        );
    }
    let multiply = |left: &str, right: &str| {
        if number.floating() {
            format!("{left} * {right}")
        } else {
            format!(
                "{left}.checked_mul({right}).unwrap_or_else(|| cdt_fatal(\"integer overflow\"))"
            )
        }
    };
    format!(
        "{{ let mut cdt_base = {left}; let mut cdt_power = u64::try_from({right}).unwrap_or_else(|_| cdt_fatal(\"invalid power exponent\")); let mut cdt_result = 1_{ty}; while cdt_power != 0 {{ if cdt_power & 1 != 0 {{ cdt_result = {}; }} cdt_power >>= 1; if cdt_power != 0 {{ cdt_base = {}; }} }} cdt_result }}",
        multiply("cdt_result", "cdt_base"),
        multiply("cdt_base", "cdt_base")
    )
}

fn conversion(value: &str, origin: Number, target: Number) -> String {
    let ty = target.rust();
    let test = match (origin.floating(), target.floating()) {
        (false, false) => {
            return format!(
                "{ty}::try_from({value}).map_err(|_| \"conversion would change the numeric value\")"
            );
        }
        (false, true) => format!(
            "{{ let cdt_magnitude = (cdt_value as i128).unsigned_abs(); cdt_magnitude == 0 || 128 - cdt_magnitude.leading_zeros() - cdt_magnitude.trailing_zeros() <= {} }}",
            target.precision()
        ),
        (true, false) => {
            let (min, limit) = target.bounds();
            format!(
                "{{ let cdt_wide = f64::from(cdt_value); cdt_wide.is_finite() && cdt_wide.fract() == 0.0 && cdt_wide >= {min}_f64 && cdt_wide < {limit}_f64 }}"
            )
        }
        (true, true) => {
            format!("(cdt_value.is_nan() || f64::from(cdt_value as {ty}) == f64::from(cdt_value))")
        }
    };
    format!(
        "{{ let cdt_value = {value}; if {test} {{ Ok(cdt_value as {ty}) }} else {{ Err(\"conversion would change the numeric value\") }} }}"
    )
}
