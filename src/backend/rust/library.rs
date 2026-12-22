use std::fmt::Write as _;

use crate::ir::{Expression, ExpressionKind as E, Literal, Native, Number, OutputStream, Type};

use super::Emitter;

impl Emitter<'_> {
    pub(super) fn interpolate(&mut self, values: &[Expression]) -> String {
        let mut code = "{ use std::fmt::Write as _; let mut cdt_text = String::new(); ".to_owned();
        for value in values {
            if let E::Literal(Literal::Text(text)) = &value.kind {
                write!(code, "cdt_text.push_str({text:?}); ").unwrap();
            } else {
                let value = self.expression(value);
                write!(code, "let _ = write!(&mut cdt_text, \"{{}}\", {value}); ").unwrap();
            }
        }
        code.push_str("cdt_text }");
        code
    }

    pub(super) fn library(
        &mut self,
        op: Native,
        values: &[Expression],
        stream: OutputStream,
        ty: Type,
    ) -> String {
        use Native::*;
        let deferred = std::mem::take(&mut self.deferred_output);
        let raw: Vec<_> = values.iter().map(|value| self.expression(value)).collect();
        let text = |index: usize| {
            if values[index].ty == Type::String {
                format!("({}).as_str()", raw[index])
            } else {
                raw[index].clone()
            }
        };
        let path = |index: usize| {
            if values[index].ty.owned() {
                format!("&({})", raw[index])
            } else {
                raw[index].clone()
            }
        };
        let bytes = |index: usize| format!("&({})[..]", raw[index]);
        let name = op.names().1;
        let module = match op {
            Print | Println | Input => "console",
            ParseInt | ParseFloat | Trim | Split | LenBytes | LenChars | StartsWith | EndsWith
            | Find => "text",
            ReadText | ReadBytes | Exists | WriteText | Open | WriteBytes | FileRead
            | FileWrite | Path => "files",
            Monotonic | Wall | Sleep => "time",
            ScheduleEvery | SchedulePending | ScheduleWait | Planner | ScheduleInterval
            | ScheduleOnce | ScheduleCron | ScheduleNext | ScheduleTake | ScheduleTimestamp
            | ScheduleTzVersion => "schedule",
            Watch | WatchPoll | WatchPath | WatchKind => "watchsys",
            CliRun | CliRegister | CliMetadata => "cli",
            ThreadSpawn | ThreadJoin => "thread",
            TaskRun | TaskYield => "task",
            Seeded | Random | TryRandom | SeedRandom | SeedTryRandom => "random",
            CheckedAdd | CheckedDiv | CheckedMul => "math",
            ContractSnapshot | ContractInvariant | ContractRequires | ContractEnsures
            | NonEmpty | Abs | Sqrt | Round | Trunc | Min | Max | Clamp => "",
        };
        if !module.is_empty() {
            self.std_modules.insert(module);
        }
        match op {
            ContractSnapshot => format!("({}).clone()", raw[0]),
            ContractInvariant | ContractRequires | ContractEnsures => {
                let label = if op == ContractInvariant {
                    "@invariant failed"
                } else if op == ContractRequires {
                    "@requires failed"
                } else {
                    "@ensures failed"
                };
                if self.verification {
                    format!("assert!({}, {label:?})", raw[0])
                } else {
                    self.fatal = true;
                    format!("{{ if !({}) {{ cdt_fatal({label:?}); }} }}", raw[0])
                }
            }
            ThreadSpawn | TaskRun => unreachable!("concurrent calls lower as function calls"),
            ThreadJoin => {
                self.fatal = true;
                let call = format!(
                    r#"({}).join().unwrap_or_else(|_| cdt_fatal("thread worker panicked"))"#,
                    raw[0]
                );
                self.propagating(&call, None)
            }
            TaskYield => "cdelta_std::task::yield_now().await".into(),
            NonEmpty => format!("!({}).is_empty()", raw[0]),
            Print | Println => {
                if self.runtime.minimal()
                    && let E::Literal(literal) = &values[0].kind
                {
                    let mut literal = match literal {
                        Literal::Boolean(value) => value.to_string(),
                        Literal::Integer(value) => value.to_string(),
                        Literal::Float(value) if values[0].ty == Type::Number(Number::F32) => {
                            (*value as f32).to_string()
                        }
                        Literal::Float(value) => value.to_string(),
                        Literal::Text(value) => value.clone(),
                    };
                    if op == Println {
                        literal.push('\n');
                    }
                    let fd = if matches!(stream, OutputStream::Stdout) {
                        1
                    } else {
                        2
                    };
                    return if deferred && fd == 1 {
                        format!("cdelta_std::console::deferred({literal:?}.as_bytes())")
                    } else {
                        format!("cdelta_std::console::literal({fd}, {literal:?}.as_bytes())")
                    };
                }
                let function = match stream {
                    OutputStream::Stdout if deferred => "buffer_stdout",
                    OutputStream::Stdout => "write_stdout",
                    OutputStream::Stderr => "write_stderr",
                };
                let borrow = if values[0].ty == Type::String {
                    "&"
                } else {
                    ""
                };
                format!(
                    "cdelta_std::console::{function}({borrow}({}), {}).map_err(|error| cdelta_std::console::IoError(error.kind()))",
                    raw[0],
                    op == Println
                )
            }
            Input => {
                let Type::Result(value, _) = ty else {
                    unreachable!()
                };
                format!(
                    "cdelta_std::console::input::<{}>({})",
                    self.rust_type(value.ty()),
                    text(0)
                )
            }
            ParseInt | ParseFloat | Trim | LenBytes | LenChars => {
                format!("cdelta_std::text::{name}({})", text(0))
            }
            Split | StartsWith | EndsWith | Find => {
                format!("cdelta_std::text::{name}({}, {})", text(0), text(1))
            }
            ReadText | ReadBytes | Exists => format!("cdelta_std::files::{name}({})", path(0)),
            WriteText | Open => format!("cdelta_std::files::{name}({}, {})", path(0), text(1)),
            WriteBytes => format!("cdelta_std::files::{name}({}, {})", path(0), bytes(1)),
            FileRead => format!("cdelta_std::files::read(&mut ({}), {})", raw[0], raw[1]),
            FileWrite => format!("cdelta_std::files::write(&mut ({}), {})", raw[0], bytes(1)),
            Path => format!("cdelta_std::files::PathBuf::from({})", text(0)),
            Monotonic | Wall => format!("cdelta_std::time::{name}()"),
            ScheduleEvery => {
                let function = if values[0].ty == Type::INT {
                    "every_int"
                } else {
                    "every"
                };
                format!("cdelta_std::schedule::{function}({})", raw[0])
            }
            Planner => {
                let state = if values.is_empty() {
                    "None".to_owned()
                } else {
                    format!("Some({})", text(0))
                };
                format!("cdelta_std::schedule::Planner::new({state})")
            }
            ScheduleInterval | ScheduleOnce => {
                format!("({}).{name}({}, {})", raw[0], text(1), raw[2])
            }
            ScheduleCron => format!(
                "({}).add_cron({}, {}, {})",
                raw[0],
                text(1),
                text(2),
                text(3)
            ),
            ScheduleNext => format!("({}).wait_next()", raw[0]),
            ScheduleTake => format!("({}).take()", raw[0]),
            ScheduleTimestamp => format!("cdelta_std::schedule::timestamp({})", text(0)),
            ScheduleTzVersion => "cdelta_std::schedule::database_version()".to_owned(),
            SchedulePending | ScheduleWait | WatchPoll => format!("({}).{name}()", raw[0]),
            Watch => format!("cdelta_std::watchsys::watch({}, {})", path(0), raw[1]),
            WatchPath | WatchKind => format!("({}).{name}()", raw[0]),
            CliRun => "cdt_cli_run()".into(),
            CliRegister | CliMetadata => unreachable!("CLI declarations are resolved statically"),
            Sleep => {
                let function = if values[0].ty == Type::INT {
                    "sleep_int"
                } else {
                    "sleep"
                };
                format!("cdelta_std::time::{function}({})", raw[0])
            }
            Seeded => format!("cdelta_std::random::Rng::seeded({})", raw[0]),
            Random | TryRandom | SeedRandom | SeedTryRandom => {
                let offset = usize::from(op.modifies_first());
                let floating = values[offset].ty == Type::Number(Number::F64);
                let top = if floating { "float" } else { "integer" };
                let callee = if offset == 1 {
                    format!("({}).{top}", raw[0])
                } else {
                    format!("cdelta_std::random::{top}")
                };
                let step = if floating && values[offset + 2].ty == Type::INT {
                    format!("({}) as f64", raw[offset + 2])
                } else {
                    raw[offset + 2].clone()
                };
                let call = format!("{callee}({}, {}, {step})", raw[offset], raw[offset + 1]);
                if matches!(op, Random | SeedRandom) {
                    self.fatal = true;
                    format!("({call}).unwrap_or_else(|error| cdt_fatal(&error.to_string()))")
                } else {
                    call
                }
            }
            CheckedAdd | CheckedDiv | CheckedMul => {
                format!("cdelta_std::math::{name}({}, {})", raw[0], raw[1])
            }
            Abs => {
                let kind = values[0].ty.number().unwrap();
                if kind.floating() {
                    format!("({}).abs()", raw[0])
                } else if !kind.signed() {
                    raw[0].clone()
                } else {
                    self.fatal = true;
                    format!(
                        "({}).checked_abs().unwrap_or_else(|| cdt_fatal(\"integer overflow\"))",
                        raw[0]
                    )
                }
            }
            Sqrt | Round | Trunc => format!("({}).{name}()", raw[0]),
            Min | Max => format!("({}).{name}({})", raw[0], raw[1]),
            Clamp => {
                self.fatal = true;
                format!(
                    "{{ let cdt_value = {}; let cdt_low = {}; let cdt_high = {}; if cdt_low <= cdt_high {{ cdt_value.clamp(cdt_low, cdt_high) }} else {{ cdt_fatal(\"invalid clamp bounds\") }} }}",
                    raw[0], raw[1], raw[2]
                )
            }
        }
    }
}
