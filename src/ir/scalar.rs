use std::fmt;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum Number {
    I8,
    I16,
    I32,
    I64,
    U8,
    U16,
    U32,
    U64,
    Usize,
    F32,
    F64,
}

impl Number {
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "i8" => Self::I8,
            "i16" => Self::I16,
            "i32" => Self::I32,
            "i64" | "int" => Self::I64,
            "u8" => Self::U8,
            "u16" => Self::U16,
            "u32" => Self::U32,
            "u64" => Self::U64,
            "usize" => Self::Usize,
            "f32" => Self::F32,
            "float" => Self::F64,
            _ => return None,
        })
    }

    pub fn rust(self) -> &'static str {
        match self {
            Self::I8 => "i8",
            Self::I16 => "i16",
            Self::I32 => "i32",
            Self::I64 => "i64",
            Self::U8 => "u8",
            Self::U16 => "u16",
            Self::U32 => "u32",
            Self::U64 => "u64",
            Self::Usize => "usize",
            Self::F32 => "f32",
            Self::F64 => "f64",
        }
    }

    pub fn signed(self) -> bool {
        matches!(self, Self::I8 | Self::I16 | Self::I32 | Self::I64)
    }

    pub fn bits(self) -> u32 {
        match self {
            Self::I8 | Self::U8 => 8,
            Self::I16 | Self::U16 => 16,
            Self::I32 | Self::U32 | Self::F32 => 32,
            Self::I64 | Self::U64 | Self::F64 => 64,
            Self::Usize => usize::BITS,
        }
    }

    pub fn floating(self) -> bool {
        matches!(self, Self::F32 | Self::F64)
    }

    pub fn precision(self) -> u32 {
        match self {
            Self::F32 => f32::MANTISSA_DIGITS,
            Self::F64 => f64::MANTISSA_DIGITS,
            _ => self.bits() - u32::from(self.signed()),
        }
    }

    pub fn bounds(self) -> (i128, i128) {
        debug_assert!(!self.floating());
        let limit = 1_i128 << self.precision();
        (if self.signed() { -limit } else { 0 }, limit)
    }

    pub fn holds(self, value: i128) -> bool {
        if self.floating() {
            let magnitude = value.unsigned_abs();
            magnitude == 0
                || 128 - magnitude.leading_zeros() - magnitude.trailing_zeros() <= self.precision()
        } else {
            let (min, limit) = self.bounds();
            (min..limit).contains(&value)
        }
    }

    pub fn lossless_into(self, target: Self) -> bool {
        if self.floating() {
            return target.floating() && self.precision() <= target.precision();
        }
        if target.floating() {
            return self.precision() <= target.precision();
        }
        let (min, limit) = self.bounds();
        let (target_min, target_limit) = target.bounds();
        min >= target_min && limit <= target_limit
    }
}

impl fmt::Display for Number {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(match self {
            Self::I64 => "int",
            Self::F64 => "float",
            _ => self.rust(),
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum Type {
    StdError(crate::ir::StdError),
    File,
    Path,
    Rng,
    Foreign(usize),
    Schedule,
    Planner,
    Watcher,
    WatchEvent,
    Thread(Atom, usize),
    TextSplit,
    Number(Number),
    Bool,
    Str,
    String,
    Range,
    Void,
    Conversion(Number),
    ConversionError,
    Error,
    Slice(Atom),
    Array(Atom),
    Dictionary(Atom, Atom),
    DictionaryIter(Atom, Atom, bool),
    DictionaryItems(Atom, Atom),
    Variant,
    VariantView,
    Enum(usize),
    Class(usize),
    ClassRef(usize, bool, bool),
    Generic(usize),
    Fixed(Atom, usize),
    WritableSlice(Atom),
    SplitPair(Atom, bool),
    SplitResult(Atom, bool),
    BoundsError,
    Option(Atom),
    Result(Atom, Atom),
}

impl Type {
    pub const INT: Self = Self::Number(Number::I64);

    pub fn number(self) -> Option<Number> {
        match self {
            Self::Number(number) => Some(number),
            _ => None,
        }
    }
}

impl fmt::Display for Type {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Number(number) => number.fmt(out),
            Self::Bool => out.write_str("bool"),
            Self::Str => out.write_str("str"),
            Self::String => out.write_str("String"),
            Self::Range => out.write_str("Range"),
            Self::StdError(error) => error.fmt(out),
            Self::File => out.write_str("File"),
            Self::Path => out.write_str("Path"),
            Self::Rng => out.write_str("Rng"),
            Self::Foreign(_) => out.write_str("opaque foreign value"),
            Self::Schedule => out.write_str("Schedule"),
            Self::Planner => out.write_str("Planner"),
            Self::Watcher => out.write_str("Watcher"),
            Self::WatchEvent => out.write_str("WatchEvent"),
            Self::Thread(item, _) => write!(out, "Thread[{item}]"),
            Self::TextSplit => out.write_str("text split iterator"),
            Self::Void => out.write_str("void"),
            Self::Conversion(number) => write!(out, "Result[{number}, ConversionError]"),
            Self::ConversionError => out.write_str("ConversionError"),
            Self::Error => out.write_str("caught error"),
            Self::Slice(item) => write!(out, "Slice[{item}]"),
            Self::Array(item) => write!(out, "Array[{item}]"),
            Self::Dictionary(key, item) => write!(out, "Dictionary[{key}, {item}]"),
            Self::DictionaryIter(..) | Self::DictionaryItems(..) => {
                out.write_str("dictionary iterator")
            }
            Self::Variant | Self::VariantView => out.write_str("Variant"),
            Self::Class(id) => write!(out, "class at declaration {id}"),
            Self::ClassRef(id, dyn_view, nullable) => write!(
                out,
                "Ref[{}{}{}]{}",
                if *dyn_view { "Dyn[" } else { "" },
                Self::Class(*id),
                if *dyn_view { "]" } else { "" },
                if *nullable { "?" } else { "" }
            ),
            Self::Enum(id) => write!(out, "enum at declaration {id}"),
            Self::Generic(id) => write!(out, "type parameter #{id}"),
            Self::Fixed(item, size) => write!(out, "[{item}; {size}]"),
            Self::WritableSlice(item) => write!(out, "Slice[{item}]"),
            Self::SplitPair(item, _) => write!(out, "(Slice[{item}], Slice[{item}])"),
            Self::SplitResult(item, _) => {
                write!(out, "Result[(Slice[{item}], Slice[{item}]), BoundsError]")
            }
            Self::BoundsError => out.write_str("BoundsError"),
            Self::Option(item) => write!(out, "Option[{item}]"),
            Self::Result(ok, err) => write!(out, "Result[{ok}, {err}]"),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum Operator {
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
    Power,
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    In,
    NotIn,
    And,
    Or,
    Nor,
    Xor,
    Xnor,
    Not,
    BitAnd,
    BitOr,
    BitXor,
    Complement,
    ShiftLeft,
    ShiftRight,
}

impl Operator {
    pub fn is_comparison(self) -> bool {
        matches!(
            self,
            Self::Equal
                | Self::NotEqual
                | Self::Less
                | Self::LessEqual
                | Self::Greater
                | Self::GreaterEqual
                | Self::In
                | Self::NotIn
        )
    }

    pub fn is_shift(self) -> bool {
        matches!(self, Self::ShiftLeft | Self::ShiftRight)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum Atom {
    StdError(crate::ir::StdError),
    File,
    Path,
    Rng,
    Foreign(usize),
    Schedule,
    Planner,
    Watcher,
    WatchEvent,
    Bytes,
    NumericRow(Number),
    BoolRow,
    WatchEvents,
    ScheduledJob,
    Enum(usize),
    Class(usize),
    Generic(usize),
    String,
    Variant,
    BoundsError,
    ConversionError,
    Number(Number),
    Bool,
    Str,
    Range,
    Void,
}

impl Atom {
    pub fn ty(self) -> Type {
        match self {
            Self::Number(number) => Type::Number(number),
            Self::ConversionError => Type::ConversionError,
            Self::BoundsError => Type::BoundsError,
            Self::Enum(id) => Type::Enum(id),
            Self::Class(id) => Type::Class(id),
            Self::Generic(id) => Type::Generic(id),
            Self::String => Type::String,
            Self::Variant => Type::Variant,
            Self::Bool => Type::Bool,
            Self::Str => Type::Str,
            Self::Range => Type::Range,
            Self::StdError(error) => Type::StdError(error),
            Self::File => Type::File,
            Self::Path => Type::Path,
            Self::Rng => Type::Rng,
            Self::Foreign(id) => Type::Foreign(id),
            Self::Schedule => Type::Schedule,
            Self::Planner => Type::Planner,
            Self::Watcher => Type::Watcher,
            Self::WatchEvent => Type::WatchEvent,
            Self::NumericRow(n) => Type::Array(Self::Number(n)),
            Self::BoolRow => Type::Array(Self::Bool),
            Self::Bytes => Type::Array(Self::Number(Number::U8)),
            Self::WatchEvents => Type::Array(Self::WatchEvent),
            Self::ScheduledJob => Type::Option(Self::String),
            Self::Void => Type::Void,
        }
    }
}

impl fmt::Display for Atom {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.ty().fmt(out)
    }
}

impl Type {
    pub fn atom(self) -> Option<Atom> {
        Some(match self {
            Self::Number(number) => Atom::Number(number),
            Self::ConversionError => Atom::ConversionError,
            Self::BoundsError => Atom::BoundsError,
            Self::Enum(id) => Atom::Enum(id),
            Self::Class(id) => Atom::Class(id),
            Self::Generic(id) => Atom::Generic(id),
            Self::String => Atom::String,
            Self::Variant => Atom::Variant,
            Self::Bool => Atom::Bool,
            Self::Str => Atom::Str,
            Self::Range => Atom::Range,
            Self::StdError(error) => Atom::StdError(error),
            Self::File => Atom::File,
            Self::Path => Atom::Path,
            Self::Rng => Atom::Rng,
            Self::Foreign(id) => Atom::Foreign(id),
            Self::Schedule => Atom::Schedule,
            Self::Planner => Atom::Planner,
            Self::Watcher => Atom::Watcher,
            Self::WatchEvent => Atom::WatchEvent,
            Self::Array(Atom::Number(Number::U8)) => Atom::Bytes,
            Self::Array(Atom::WatchEvent) => Atom::WatchEvents,
            Self::Option(Atom::String) => Atom::ScheduledJob,
            Self::Void => Atom::Void,
            _ => return None,
        })
    }
}

impl Type {
    pub fn owned(self) -> bool {
        matches!(
            self,
            Self::String
                | Self::Variant
                | Self::Array(_)
                | Self::Dictionary(..)
                | Self::File
                | Self::Path
                | Self::Rng
                | Self::Foreign(_)
                | Self::Schedule
                | Self::Planner
                | Self::Watcher
                | Self::WatchEvent
                | Self::Thread(..)
                | Self::Class(_)
        )
    }

    pub fn linear(self) -> bool {
        self.owned()
            || self == Self::TextSplit
            || match self {
                Self::Option(item) => item.ty().owned(),
                Self::Result(ok, err) => ok.ty().owned() || err.ty().owned(),
                _ => false,
            }
    }

    pub fn equatable(self) -> bool {
        match self {
            Self::Class(_)
            | Self::ClassRef(..)
            | Self::Variant
            | Self::VariantView
            | Self::DictionaryIter(..)
            | Self::DictionaryItems(..)
            | Self::Error
            | Self::File
            | Self::Rng
            | Self::Foreign(_)
            | Self::Schedule
            | Self::Planner
            | Self::Watcher
            | Self::WatchEvent
            | Self::Thread(..)
            | Self::TextSplit
            | Self::Void
            | Self::Conversion(_) => false,
            Self::Array(item)
            | Self::Fixed(item, _)
            | Self::Slice(item)
            | Self::WritableSlice(item)
            | Self::Option(item) => item.ty().equatable(),
            Self::Dictionary(key, item) | Self::Result(key, item) => {
                key.ty().equatable() && item.ty().equatable()
            }
            _ => true,
        }
    }
}

impl Atom {
    pub fn key(self) -> bool {
        matches!(
            self,
            Self::Bool | Self::String | Self::Enum(_) | Self::Generic(_)
        ) || matches!(self, Self::Number(number) if !number.floating())
    }
}
