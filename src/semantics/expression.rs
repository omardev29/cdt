use crate::{
    diagnostics::{Diagnostic, Position},
    ir::{
        Expression, ExpressionKind as Kind, Literal, Native, Number, Operator, RangeMember, Type,
    },
    syntax::ast::{Expression as Source, ExpressionKind as Syntax},
};

use super::{Checker, constants, integer_type, require_type};

impl Checker<'_> {
    pub fn expression(
        &mut self,
        source: &Source,
        context: Option<Type>,
        guaranteed: bool,
    ) -> Result<Expression, Diagnostic> {
        let position = source.position;
        let numeric = context.and_then(Type::number);
        let expression = match &source.kind {
            Syntax::Integer(value) => {
                integer_literal(position, i128::from(*value), numeric.unwrap_or(Number::I64))?
            }
            Syntax::Float(raw) => float_literal(
                position,
                raw,
                numeric
                    .filter(|kind| kind.floating())
                    .unwrap_or(Number::F64),
            )?,
            Syntax::Boolean(value) => {
                Expression::literal(position, Type::Bool, Literal::Boolean(*value))
            }
            Syntax::Text(value) => {
                Expression::literal(position, Type::Str, Literal::Text(value.clone()))
            }
            Syntax::Interpolate(parts) => {
                let parts = parts
                    .iter()
                    .map(|part| {
                        let value = self.expression(part, None, guaranteed)?;
                        super::library::displayable(&value)?;
                        Ok(value)
                    })
                    .collect::<Result<_, Diagnostic>>()?;
                Expression::new(position, Type::String, Kind::Interpolate(parts))
            }
            Syntax::Assemble(id, fields) => {
                let fields = fields
                    .iter()
                    .map(|(slot, source)| {
                        Ok((slot.clone(), self.expression(source, None, guaranteed)?))
                    })
                    .collect::<Result<_, Diagnostic>>()?;
                Expression::new(position, Type::Class(*id), Kind::Assemble(*id, fields))
            }
            Syntax::DynIs(owner, id) => {
                let owner = self.expression(owner, None, guaranteed)?;
                Expression::new(position, Type::Bool, Kind::DynIs(Box::new(owner), *id))
            }
            Syntax::DynReceiver(owner, id) => {
                let owner = self.expression(owner, None, guaranteed)?;
                Expression::new(
                    position,
                    Type::Class(*id),
                    Kind::DynReceiver(Box::new(owner), *id),
                )
            }
            Syntax::Null => self.null_literal(context, position)?,
            Syntax::Member(owner, name, args) => {
                self.class_member(owner, name, args.as_deref(), position, guaranteed)?
            }
            Syntax::Name(name) => {
                if self.lookup(name).is_none() {
                    if self.has_member(name) {
                        return self.implicit_member(name, None, position, guaranteed);
                    }
                    if name == "self" && self.in_constructor() {
                        return Err(Diagnostic::new(
                            position,
                            "an incomplete receiver cannot escape its constructor",
                        ));
                    }
                }
                if let Some(&(id, variant)) = self.constructors.get(name) {
                    let value = self.enum_constructor(id, variant, &[], position, guaranteed)?;
                    if context == Some(Type::Variant) {
                        return Self::pack_variant(value);
                    }
                    return Ok(value);
                }
                if name == "None" && self.lookup(name).is_none() {
                    return self.construct(
                        crate::ir::Tag::None,
                        &[],
                        position,
                        guaranteed,
                        context,
                    );
                }
                let binding = self.binding(name, position)?;
                let kind = if let Some(constant) = binding.constant {
                    self.folded_reads.borrow_mut().insert(binding.symbol);
                    Kind::Literal(constant)
                } else if binding.global {
                    Kind::Global(binding.symbol)
                } else {
                    Kind::Load(binding.symbol)
                };
                Expression::new(position, binding.declared, kind)
            }
            Syntax::Unary(operator, operand) => {
                self.unary(position, *operator, operand, context, guaranteed)?
            }
            Syntax::Binary(left, operator, right) => {
                if let Some(value) = self.null_comparison(left, *operator, right, guaranteed) {
                    value?
                } else {
                    self.binary(position, *operator, left, right, context, guaranteed)?
                }
            }
            Syntax::Call(name, argument, types) => {
                if let Some(member) = name.strip_prefix("#method_")
                    && let Some((owner, rest)) = argument.split_first()
                    && self.class_receiver(&owner.value)
                {
                    return self.class_member(
                        &owner.value,
                        member,
                        Some(rest),
                        position,
                        guaranteed,
                    );
                }
                if self.lookup(name).is_none() && self.has_member(name) {
                    self.implicit_member(name, Some(argument), position, guaranteed)?
                } else {
                    self.call_function(name, argument, types, position, guaranteed, context)?
                }
            }
            Syntax::TextView(owner) => {
                if self.class_receiver(owner) {
                    return self.class_member(owner, "view", Some(&[]), position, guaranteed);
                }
                let value = self.expression(owner, None, guaranteed)?;
                if !matches!(value.kind, Kind::Load(_) | Kind::Field(..)) {
                    return Err(Diagnostic::new(
                        owner.position,
                        "a text view requires a named owner or field",
                    ));
                }
                match value.ty {
                    Type::String => {
                        Expression::new(position, Type::Str, Kind::TextView(Box::new(value)))
                    }
                    Type::Fixed(item, _)
                    | Type::Array(item)
                    | Type::WritableSlice(item)
                    | Type::Slice(item) => Expression::new(
                        position,
                        Type::Slice(item),
                        Kind::ArrayView(Box::new(value)),
                    ),
                    ty => {
                        return Err(Diagnostic::new(
                            position,
                            format!("{ty} does not provide a view"),
                        ));
                    }
                }
            }
            Syntax::Fixed(values) => self.array_literal(values, position, context, guaranteed)?,
            Syntax::Dictionary(pairs) => {
                self.dictionary_literal(pairs, position, context, guaranteed)?
            }
            Syntax::Collection(owner, op, args) => {
                if self.class_receiver(owner) {
                    let args: Vec<_> = args
                        .iter()
                        .cloned()
                        .map(|value| crate::syntax::ast::Argument { name: None, value })
                        .collect();
                    return self.class_member(owner, op.name(), Some(&args), position, guaranteed);
                }
                self.collection_call(owner, *op, args, position, guaranteed)?
            }
            Syntax::Split(owner, cut) => {
                let Syntax::Name(name) = &owner.kind else {
                    return Err(Diagnostic::new(
                        owner.position,
                        "split_at() requires a named array or slice",
                    ));
                };
                let binding = self.binding(name, owner.position)?;
                let owner = self.expression(owner, None, guaranteed)?;
                let (item, writable) = match owner.ty {
                    Type::Fixed(item, _) | Type::Array(item) => {
                        (item, binding.mutable || binding.parameter)
                    }
                    Type::Slice(item) => (item, false),
                    Type::WritableSlice(item) => (item, true),
                    ty => return Err(Diagnostic::new(position, format!("cannot split {ty}"))),
                };
                let cut = self.expect(cut, Type::INT, guaranteed)?;
                Expression::new(
                    position,
                    Type::SplitResult(item, writable),
                    Kind::Split(Box::new(owner), Box::new(cut), writable),
                )
            }
            Syntax::TextAppend(owner, suffix) => {
                if self.class_receiver(owner) {
                    return self.class_member(
                        owner,
                        "append",
                        Some(&[crate::syntax::ast::Argument {
                            name: None,
                            value: *suffix.clone(),
                        }]),
                        position,
                        guaranteed,
                    );
                }
                if let Syntax::Name(name) = &owner.kind
                    && let Some(binding) = self.lookup(name)
                    && !binding.mutable
                    && !binding.parameter
                {
                    return Err(Diagnostic::new(
                        owner.position,
                        "append() needs an owner that can be modified",
                    ));
                }
                let owner = self.expect(owner, Type::String, guaranteed)?;
                if !matches!(owner.kind, Kind::Load(_) | Kind::Field(..)) {
                    return Err(Diagnostic::new(
                        owner.position,
                        "append() needs a named String or field",
                    ));
                }
                let suffix = self.expect(suffix, Type::Str, guaranteed)?;
                Expression::new(
                    position,
                    Type::Void,
                    Kind::TextAppend(Box::new(owner), Box::new(suffix)),
                )
            }
            Syntax::Range(arguments) => {
                self.require_prelude("range", position)?;
                let arguments = arguments
                    .iter()
                    .map(|arg| self.expect(arg, Type::INT, guaranteed))
                    .collect::<Result<Vec<_>, _>>()?;
                if guaranteed
                    && let [_, _, step] = arguments.as_slice()
                    && constants::integer(step) == Some(0)
                {
                    return Err(Diagnostic::new(
                        step.position,
                        "range() step cannot be zero",
                    ));
                }
                Expression::new(position, Type::Range, Kind::Range(arguments))
            }
            Syntax::RangeMember(value, member) => {
                if matches!(member, RangeMember::Length) {
                    self.require_prelude("len", position)?;
                }
                let value = self.expression(value, None, guaranteed)?;
                if !(matches!(member, RangeMember::Length)
                    && matches!(
                        value.ty,
                        Type::Str
                            | Type::String
                            | Type::Slice(_)
                            | Type::WritableSlice(_)
                            | Type::Fixed(..)
                            | Type::Array(_)
                            | Type::Dictionary(..)
                    ))
                {
                    require_type(value.position, value.ty, Type::Range)?;
                }
                Expression::new(
                    position,
                    Type::INT,
                    Kind::RangeMember(Box::new(value), *member),
                )
            }
            Syntax::RangeIndex(value, index) => self.index(value, index, position, guaranteed)?,
            Syntax::RangeSlice(value, bounds) => {
                let value = self.expect(value, Type::Range, guaranteed)?;
                let [start, stop, step] = bounds.each_ref().map(Option::as_deref);
                let mut lower = |bound: Option<&Source>| {
                    bound
                        .map(|bound| self.expect(bound, Type::INT, guaranteed).map(Box::new))
                        .transpose()
                };
                let bounds = [lower(start)?, lower(stop)?, lower(step)?];
                if guaranteed
                    && let Some(step) = &bounds[2]
                    && constants::integer(step) == Some(0)
                {
                    return Err(Diagnostic::new(
                        step.position,
                        "range slice step cannot be zero",
                    ));
                }
                Expression::new(
                    position,
                    Type::Range,
                    Kind::RangeSlice(Box::new(value), bounds),
                )
            }
            Syntax::RangeSearch(value, method, argument) => {
                if self.class_receiver(value) {
                    let name = match method {
                        crate::ir::RangeSearch::Count => "count",
                        crate::ir::RangeSearch::Index => "index",
                    };
                    return self.class_member(
                        value,
                        name,
                        Some(&[crate::syntax::ast::Argument {
                            name: None,
                            value: *argument.clone(),
                        }]),
                        position,
                        guaranteed,
                    );
                }
                let value = self.expect(value, Type::Range, guaranteed)?;
                let argument = self.expect(argument, Type::INT, guaranteed)?;
                Expression::new(
                    position,
                    Type::INT,
                    Kind::RangeSearch(Box::new(value), *method, Box::new(argument)),
                )
            }
            Syntax::Select { condition, yes, no } => {
                let condition = self.condition(condition, guaranteed)?;
                let known = constants::boolean(&condition);
                let common = context.or_else(|| self.hint(yes)).or_else(|| self.hint(no));
                let yes = self.expression(yes, common, guaranteed && known == Some(true))?;
                let no = self.expression(no, common, guaranteed && known == Some(false))?;
                require_type(position, no.ty, yes.ty)?;
                Expression::new(
                    position,
                    yes.ty,
                    Kind::Select {
                        condition: Box::new(condition),
                        yes: Box::new(yes),
                        no: Box::new(no),
                    },
                )
            }
            Syntax::Convert {
                value,
                target,
                checked,
            } => {
                if *checked && self.lookup("convert").is_some() {
                    return Err(Diagnostic::new(
                        position,
                        "binding 'convert' is not callable",
                    ));
                }
                let value = self.expression(value, None, guaranteed)?;
                let origin = require_number(&value)?;
                if !checked && !origin.lossless_into(*target) {
                    return Err(Diagnostic::new(
                        position,
                        format!(
                            "conversion from {origin} to {target} can lose information; use convert"
                        ),
                    ));
                }
                let ty = if *checked {
                    Type::Conversion(*target)
                } else {
                    Type::Number(*target)
                };
                Expression::new(
                    position,
                    ty,
                    Kind::Convert {
                        value: Box::new(value),
                        target: *target,
                        checked: *checked,
                    },
                )
            }
            Syntax::Propagate(value) => {
                let value = self.expression(value, None, guaranteed)?;
                let target = match value.ty {
                    Type::Conversion(number) => Type::Number(number),
                    Type::Result(ok, _) => ok.ty(),
                    Type::SplitResult(item, writable) => Type::SplitPair(item, writable),
                    _ => return Err(Diagnostic::new(position, "'?' expects a Result value")),
                };
                Expression::new(position, target, Kind::Propagate(Box::new(value)))
            }
        };
        if context == Some(Type::Variant) && expression.ty != Type::Variant {
            return Self::pack_variant(expression);
        }
        Ok(expression)
    }

    fn require_prelude(&self, name: &str, position: Position) -> Result<(), Diagnostic> {
        if self.lookup(name).is_some() {
            Err(Diagnostic::new(
                position,
                format!("binding '{name}' is not callable"),
            ))
        } else {
            Ok(())
        }
    }

    pub(super) fn hint(&self, source: &Source) -> Option<Type> {
        match &source.kind {
            Syntax::Name(name) => self.lookup(name).map(|binding| binding.declared),
            Syntax::TextAppend(..) => Some(Type::Void),
            Syntax::Range(_) | Syntax::RangeSlice(..) => Some(Type::Range),
            Syntax::RangeMember(..) | Syntax::RangeIndex(..) | Syntax::RangeSearch(..) => {
                Some(Type::INT)
            }
            Syntax::Convert {
                target,
                checked: false,
                ..
            } => Some(Type::Number(*target)),
            Syntax::Unary(Operator::Not, _) | Syntax::Boolean(_) => Some(Type::Bool),
            Syntax::Unary(_, operand) => self.hint(operand),
            Syntax::Binary(_, operator, _) if operator.is_comparison() || is_logical(*operator) => {
                Some(Type::Bool)
            }
            Syntax::Binary(left, operator, right) => self.hint(left).or_else(|| {
                (!operator.is_shift() && *operator != Operator::Power)
                    .then(|| self.hint(right))
                    .flatten()
            }),
            _ => None,
        }
    }

    fn unary(
        &mut self,
        position: Position,
        operator: Operator,
        operand: &Source,
        context: Option<Type>,
        guaranteed: bool,
    ) -> Result<Expression, Diagnostic> {
        if operator == Operator::Subtract
            && let Syntax::Integer(magnitude) = operand.kind
        {
            return integer_literal(
                position,
                -i128::from(magnitude),
                context.and_then(Type::number).unwrap_or(Number::I64),
            );
        }
        let operand = if operator == Operator::Not {
            self.condition(operand, guaranteed)?
        } else {
            self.expression(operand, context, guaranteed)?
        };
        match operator {
            Operator::Not => {}
            Operator::Complement => {
                integer_type(operand.position, operand.ty)?;
            }
            Operator::Add | Operator::Subtract => {
                let number = require_number(&operand)?;
                if operator == Operator::Subtract && !number.signed() && !number.floating() {
                    return Err(Diagnostic::new(
                        position,
                        "cannot negate an unsigned integer",
                    ));
                }
            }
            _ => unreachable!("invalid unary operator"),
        }
        Ok(Expression::new(
            position,
            operand.ty,
            Kind::Unary(operator, Box::new(operand)),
        ))
    }

    pub(super) fn condition(
        &mut self,
        source: &Source,
        guaranteed: bool,
    ) -> Result<Expression, Diagnostic> {
        let value = self.expression(source, None, guaranteed)?;
        let position = source.position;
        match value.ty {
            Type::Bool => Ok(value),
            Type::Number(number) => {
                let zero = integer_literal(position, 0, number)?;
                Ok(binary(
                    position,
                    Type::Bool,
                    Operator::NotEqual,
                    value,
                    zero,
                ))
            }
            Type::Str | Type::String | Type::Array(_) | Type::Fixed(..) => {
                if let Kind::Literal(Literal::Text(text)) = &value.kind {
                    return Ok(Expression::literal(
                        position,
                        Type::Bool,
                        Literal::Boolean(!text.is_empty()),
                    ));
                }
                Ok(Expression::new(
                    position,
                    Type::Bool,
                    Kind::Native(
                        Native::NonEmpty,
                        vec![value],
                        crate::ir::OutputStream::Stdout,
                    ),
                ))
            }
            ty => Err(Diagnostic::new(
                position,
                format!(
                    "expected bool, a number, a string, or an array in a condition; found {ty}"
                ),
            )),
        }
    }

    fn binary(
        &mut self,
        position: Position,
        operator: Operator,
        left: &Source,
        right: &Source,
        context: Option<Type>,
        guaranteed: bool,
    ) -> Result<Expression, Diagnostic> {
        use Operator::*;
        if matches!(operator, In | NotIn) {
            let right = self.expression(right, None, guaranteed)?;
            if let Type::Dictionary(key, _) = right.ty {
                let left = self.dictionary_key(left, key, guaranteed)?;
                return Ok(binary(position, Type::Bool, operator, left, right));
            }
            require_type(right.position, right.ty, Type::Range)?;
            let left = self.expect(left, Type::INT, guaranteed)?;
            return Ok(binary(position, Type::Bool, operator, left, right));
        }
        if is_logical(operator) {
            let condition = left;
            let truthy = matches!(operator, And | Or);
            let left = if truthy {
                self.condition(left, guaranteed)?
            } else {
                self.expect(left, Type::Bool, guaranteed)?
            };
            let known = constants::boolean(&left);
            let skipped = match operator {
                And if known == Some(false) => Some(false),
                Or | Nor if known == Some(true) => Some(operator == Or),
                _ => None,
            };
            if let Some(value) = skipped {
                return Ok(Expression::literal(
                    position,
                    Type::Bool,
                    Literal::Boolean(value),
                ));
            }
            let before = self.present_refs.clone();
            if operator == And {
                self.mark_present(condition, true);
            }
            let evaluate = guaranteed && (known.is_some() || matches!(operator, Xor | Xnor));
            let right = if truthy {
                self.condition(right, evaluate)
            } else {
                self.expect(right, Type::Bool, evaluate)
            };
            self.present_refs = before;
            let right = right?;
            return Ok(binary(position, Type::Bool, operator, left, right));
        }

        let left_hint = context
            .filter(|ty| ty.number().is_some())
            .or_else(|| self.hint(left));
        let separate_right = operator.is_shift() || operator == Power;
        let common = left_hint.or_else(|| (!separate_right).then(|| self.hint(right)).flatten());
        let left = self.expression(left, common, guaranteed)?;
        if let Type::Class(id) = left.ty
            && matches!(operator, Equal | NotEqual)
        {
            let (declaring, method) = self.classes.method(id, "equals").ok_or_else(|| {
                Diagnostic::new(position, "class equality needs an equals method")
            })?;
            if method.result != Type::Bool
                || method.parameters != [Type::Class(declaring)]
                || method.private
            {
                return Err(Diagnostic::new(
                    position,
                    "class equality needs a public equals(other: Class) -> bool",
                ));
            }
            let name = super::classes::specialized_symbol(&method.symbol, declaring, id);
            let result = self.call_member(
                &name,
                left,
                &[crate::syntax::ast::Argument {
                    name: None,
                    value: right.clone(),
                }],
                position,
                guaranteed,
            )?;
            return Ok(if operator == NotEqual {
                Expression::new(position, Type::Bool, Kind::Unary(Not, Box::new(result)))
            } else {
                result
            });
        }
        let right = self.expression(
            right,
            if separate_right {
                None
            } else {
                common.or(Some(left.ty))
            },
            guaranteed,
        )?;

        match operator {
            Equal | NotEqual => {
                require_type(right.position, right.ty, left.ty)?;
                if !left.ty.equatable() {
                    return Err(Diagnostic::new(
                        position,
                        format!("{} does not support equality", left.ty),
                    ));
                }
            }
            Less | LessEqual | Greater | GreaterEqual => {
                require_number(&left)?;
                require_type(right.position, right.ty, left.ty)?;
            }
            ShiftLeft | ShiftRight => {
                let number = integer_type(left.position, left.ty)?;
                integer_type(right.position, right.ty)?;
                if constants::integer(&right)
                    .is_some_and(|count| !(0..i128::from(number.bits())).contains(&count))
                {
                    return Err(Diagnostic::new(
                        right.position,
                        "shift distance is outside the integer width",
                    ));
                }
            }
            BitAnd | BitOr | BitXor => {
                integer_type(left.position, left.ty)?;
                require_type(right.position, right.ty, left.ty)?;
            }
            Power => {
                let number = require_number(&left)?;
                if number.floating() {
                    require_number(&right)?;
                } else {
                    integer_type(right.position, right.ty)?;
                }
                if matches!(constants::evaluate(&right), Some(Literal::Integer(value)) if value < 0)
                    || matches!(constants::evaluate(&right), Some(Literal::Float(value)) if value < 0.0 || value.is_nan())
                {
                    return Err(Diagnostic::new(
                        right.position,
                        "power exponent must be nonnegative and not NaN",
                    ));
                }
            }
            Add | Subtract | Multiply | Divide | Remainder => {
                let number = require_number(&left)?;
                require_type(right.position, right.ty, left.ty)?;
                if guaranteed
                    && !number.floating()
                    && matches!(operator, Divide | Remainder)
                    && constants::integer(&right) == Some(0)
                {
                    return Err(Diagnostic::new(right.position, "integer divisor is zero"));
                }
            }
            _ => unreachable!("invalid binary operator"),
        }
        let ty = if operator.is_comparison() {
            Type::Bool
        } else {
            left.ty
        };
        Ok(binary(position, ty, operator, left, right))
    }
}

fn binary(
    position: Position,
    ty: Type,
    operator: Operator,
    left: Expression,
    right: Expression,
) -> Expression {
    Expression::new(
        position,
        ty,
        Kind::Binary(Box::new(left), operator, Box::new(right)),
    )
}

fn is_logical(operator: Operator) -> bool {
    matches!(
        operator,
        Operator::And | Operator::Or | Operator::Nor | Operator::Xor | Operator::Xnor
    )
}

fn require_number(value: &Expression) -> Result<Number, Diagnostic> {
    value.ty.number().ok_or_else(|| {
        Diagnostic::new(
            value.position,
            format!("expected a numeric type, found {}", value.ty),
        )
    })
}

fn integer_literal(
    position: Position,
    value: i128,
    number: Number,
) -> Result<Expression, Diagnostic> {
    if !number.holds(value) {
        return Err(Diagnostic::new(
            position,
            format!(
                "integer literal is out of range for {number} or cannot be represented exactly"
            ),
        ));
    }
    let literal = if number.floating() {
        Literal::Float(value as f64)
    } else {
        Literal::Integer(value)
    };
    Ok(Expression::literal(position, Type::Number(number), literal))
}

fn float_literal(position: Position, raw: &str, number: Number) -> Result<Expression, Diagnostic> {
    let value = if number == Number::F32 {
        raw.parse::<f32>().ok().map(f64::from)
    } else {
        raw.parse::<f64>().ok()
    };
    let value = value.filter(|value| value.is_finite()).ok_or_else(|| {
        Diagnostic::new(
            position,
            format!("floating-point literal is out of range for {number}"),
        )
    })?;
    Ok(Expression::literal(
        position,
        Type::Number(number),
        Literal::Float(value),
    ))
}
