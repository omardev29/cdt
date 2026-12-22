use crate::diagnostics::{Diagnostic, Position};
use std::collections::{HashMap, HashSet};

const WALL: &[&str] = &[
    "unused-variable",
    "unused-parameter",
    "unused-function",
    "unused-result",
    "shadow",
    "unreachable-code",
    "constant-condition",
    "self-assignment",
    "redundant-comparison",
    "empty-loop",
    "duplicate-key",
    "infinite-recursion",
    "conditional-fault",
];
const EXTRA: &[&str] = &[
    "counterexample",
    "float-equal",
    "invalid-conversion",
    "possible-overflow",
    "possible-bounds",
];

#[derive(Default)]
pub struct Warnings {
    pub deep: bool,
    all: bool,
    extra: bool,
    error: bool,
    silent: bool,
    enabled: HashMap<String, bool>,
    promoted: HashMap<String, bool>,
}
impl Warnings {
    pub fn parse(&mut self, flag: &str) -> Result<(), String> {
        match flag {
            "-w" => self.silent = true,
            "-Wall" => self.all = true,
            "-Wextra" => self.extra = true,
            "-Werror" => self.error = true,
            "-Wno-error" => self.error = false,
            _ => {
                let raw = &flag[2..];
                let positive = !raw.starts_with("no-");
                let raw = raw.strip_prefix("no-").unwrap_or(raw);
                let name = raw.strip_prefix("error=").unwrap_or(raw);
                if !WALL.contains(&name) && !EXTRA.contains(&name) {
                    return Err(format!("unknown warning option '{flag}'"));
                }
                if name != raw {
                    self.promoted.insert(name.into(), positive);
                    if positive {
                        self.enabled.insert(name.into(), true);
                    }
                } else {
                    self.enabled.insert(name.into(), positive);
                }
            }
        }
        Ok(())
    }
    pub fn active(&self) -> bool {
        !self.silent && (self.all || self.extra || !self.enabled.is_empty())
    }
    fn level(&self, name: &str) -> Option<bool> {
        if self.silent {
            return None;
        }
        let default = self.deep && name == "counterexample"
            || self.all && WALL.contains(&name)
            || self.extra && EXTRA.contains(&name);
        self.enabled
            .get(name)
            .copied()
            .unwrap_or(default)
            .then(|| self.promoted.get(name).copied().unwrap_or(self.error))
    }
}
pub(super) struct Report<'a> {
    pub flags: &'a Warnings,
    pub errors: Vec<Diagnostic>,
    pub warnings: Vec<Diagnostic>,
    seen: HashSet<(Position, &'static str)>,
}
impl<'a> Report<'a> {
    pub fn new(flags: &'a Warnings) -> Self {
        Self {
            flags,
            errors: vec![],
            warnings: vec![],
            seen: Default::default(),
        }
    }
    pub fn warn(&mut self, at: Position, kind: &'static str, message: impl Into<String>) {
        let Some(error) = self.flags.level(kind) else {
            return;
        };
        if !self.seen.insert((at, kind)) {
            return;
        }
        let message = message.into();
        if error {
            self.errors
                .push(Diagnostic::new(at, format!("[{kind}] {message}")))
        } else {
            self.warnings
                .push(Diagnostic::new(at, message).warning(kind))
        }
    }
}
