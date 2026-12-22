use std::fmt;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum StdError {
    Io,
    Input,
    Parse,
    File,
    Math,
    Random,
    Time,
    Foreign,
    Schedule,
    Watch,
}

impl StdError {
    pub const ALL: [Self; 10] = [
        Self::Io,
        Self::Input,
        Self::Parse,
        Self::File,
        Self::Math,
        Self::Random,
        Self::Time,
        Self::Foreign,
        Self::Schedule,
        Self::Watch,
    ];

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|ty| name == ty.name())
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Io => "IoError",
            Self::Input => "InputError",
            Self::Parse => "ParseError",
            Self::File => "FileError",
            Self::Math => "MathError",
            Self::Random => "RandomError",
            Self::Time => "TimeError",
            Self::Foreign => "ForeignError",
            Self::Schedule => "ScheduleError",
            Self::Watch => "WatchError",
        }
    }

    pub const fn module(self) -> &'static str {
        match self {
            Self::Io | Self::Input => "console",
            Self::Parse => "text",
            Self::File => "files",
            Self::Math => "math",
            Self::Random => "random",
            Self::Time => "time",
            Self::Foreign => "foreign",
            Self::Schedule => "schedule",
            Self::Watch => "watchsys",
        }
    }
}

impl fmt::Display for StdError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(self.name())
    }
}

macro_rules! builtins {
    ($( $kind:ident => $module:literal : $name:literal ),* $(,)?) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        pub enum Native { $($kind,)* }

        impl Native {
            pub const ALL: &'static [Self] = &[$(Self::$kind,)*];

            pub const fn names(self) -> (&'static str, &'static str) {
                match self { $(Self::$kind => ($module, $name),)* }
            }

            pub fn lookup(symbol: &str) -> Option<Self> {
                let mut parts = symbol.strip_prefix("#std.").map(|name| name.splitn(2, '.'));
                let qualified = parts.as_mut().and_then(|parts| Some((parts.next()?, parts.next()?)));
                Self::ALL.iter().copied().find(|op| {
                    let (module, name) = op.names();
                    if let Some((group, member)) = qualified {
                        module == group && name == member
                    } else {
                        symbol == name && (op.in_prelude() || module.is_empty())
                    }
                })
            }
        }
    };
}

builtins! {
    ThreadSpawn => "thread": "spawn", ThreadJoin => "thread": "join",
    TaskRun => "task": "run", TaskYield => "task": "yield_now",
    ContractRequires => "": "#contract_requires", ContractEnsures => "": "#contract_ensures",
    ContractInvariant => "": "#contract_invariant", ContractSnapshot => "": "#contract_snapshot",
    NonEmpty => "": "#non_empty",
    Print => "console": "print", Println => "console": "println", Input => "console": "input",
    ParseInt => "text": "parse_int", ParseFloat => "text": "parse_float",
    Trim => "text": "trim", Split => "text": "split", LenBytes => "text": "len_bytes",
    LenChars => "text": "len_chars", StartsWith => "text": "starts_with",
    EndsWith => "text": "ends_with", Find => "text": "find",
    ReadText => "fs": "read_text", WriteText => "fs": "write_text",
    ReadBytes => "fs": "read_bytes", WriteBytes => "fs": "write_bytes",
    Exists => "fs": "exists", Open => "fs": "open", Path => "fs": "Path.new",
    FileRead => "": "#method_read", FileWrite => "": "#method_write",
    Abs => "math": "abs", Min => "math": "min", Max => "math": "max", Clamp => "math": "clamp",
    Sqrt => "math": "sqrt", Round => "math": "round", Trunc => "math": "trunc",
    CheckedAdd => "math": "checked_add", CheckedMul => "math": "checked_mul",
    CheckedDiv => "math": "checked_div", Monotonic => "time": "monotonic_now",
    Wall => "time": "wall_now", Sleep => "time": "sleep", Random => "random": "random", TryRandom => "random": "try_random",
    ScheduleEvery => "schedule": "every", SchedulePending => "schedule": "pending",
    ScheduleWait => "schedule": "wait",
    Planner => "schedule": "planner", ScheduleInterval => "schedule": "add_interval",
    ScheduleOnce => "schedule": "add_once", ScheduleCron => "schedule": "add_cron",
    ScheduleNext => "schedule": "next", ScheduleTake => "schedule": "take",
    ScheduleTimestamp => "schedule": "timestamp", ScheduleTzVersion => "schedule": "tz_version",
     Watch => "watchsys": "watch",
    WatchPoll => "watchsys": "poll", WatchPath => "watchsys": "path",
    WatchKind => "watchsys": "kind", CliRun => "cli": "run", CliRegister => "cli": "command", CliMetadata => "cli": "option",
    Seeded => "random": "Rng.seeded", SeedRandom => "": "#method_random",
    SeedTryRandom => "": "#method_try_random",
}

impl Native {
    pub const fn in_prelude(self) -> bool {
        matches!(
            self,
            Self::Print | Self::Println | Self::Input | Self::Random
        )
    }

    pub fn import_help(symbol: &str) -> Option<String> {
        Self::ALL.iter().find_map(|op| {
            let (module, member) = op.names();
            (!module.is_empty() && !op.in_prelude() && symbol == member)
                .then(|| format!("add 'import std.{module}' and call '{module}.{member}'"))
        })
    }

    pub fn from_method(name: &str) -> Option<Self> {
        Some(match name {
            "read" => Self::FileRead,
            "write" => Self::FileWrite,
            "random" => Self::SeedRandom,
            "try_random" => Self::SeedTryRandom,
            _ => return None,
        })
    }

    pub fn modifies_first(self) -> bool {
        matches!(
            self,
            Self::FileRead
                | Self::FileWrite
                | Self::SeedRandom
                | Self::SeedTryRandom
                | Self::SchedulePending
                | Self::ScheduleWait
                | Self::ScheduleInterval
                | Self::ScheduleOnce
                | Self::ScheduleCron
                | Self::ScheduleNext
                | Self::ScheduleTake
                | Self::WatchPoll
        )
    }
}
