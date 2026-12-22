use super::*;
use values::{merge, refine};

pub(super) enum Exit {
    Next,
    Break,
    Continue,
    Return(V),
    Unknown,
}

impl Analysis<'_> {
    pub(super) fn root(&mut self, body: &[Statement], mut state: State) {
        self.fuel = 4096;
        self.conditional = false;
        self.block(body, &mut state);
    }

    pub(super) fn block(&mut self, body: &[Statement], s: &mut State) -> Exit {
        for stmt in body {
            if self.fuel == 0 && (self.in_loop > 0 || !self.calls.is_empty()) {
                s.clear();
                self.conditional = true;
                return Exit::Unknown;
            }
            if self.in_loop > 0 || !self.calls.is_empty() {
                self.fuel -= 1;
            }
            let at = stmt.position;
            match &stmt.kind {
                S::Bind { symbol, value, .. } | S::Assign { symbol, value } => {
                    let v = self.expr(value, s);
                    s.insert(symbol.clone(), v);
                }
                S::Declare { symbol, ty } => {
                    s.insert(symbol.clone(), V::typed(*ty));
                }
                S::Discard(x) | S::Throw(x) => {
                    self.expr(x, s);
                    if matches!(stmt.kind, S::Throw(_)) {
                        return Exit::Return(V::Unknown);
                    }
                }
                S::Return(x) => {
                    let v = x.as_ref().map(|x| self.expr(x, s)).unwrap_or_default();
                    if self.entry && self.stack.is_empty() && matches!(v,V::Int(a,b) if b<0||a>255)
                    {
                        self.fault(at, "main exit status must be between 0 and 255");
                    }
                    return Exit::Return(v);
                }
                S::Break => return Exit::Break,
                S::Continue => return Exit::Continue,
                S::PutField(place, value) => {
                    self.expr(place, s);
                    self.expr(value, s);
                }
                S::AssignIndex {
                    owner,
                    index,
                    value,
                    previous,
                } => {
                    let key = self.expr(index, s);
                    let base = self.expr(owner, s);
                    if previous.is_some() || !matches!(owner.ty, Type::Dictionary(..)) {
                        self.index(at, owner.ty, &base, &key);
                    }
                    self.expr(value, s);
                    if let E::Load(name) = &owner.kind
                        && let Some(V::Dict(keys)) = s.get_mut(name)
                    {
                        if let Some(key) = key.key() {
                            keys.insert(key);
                        } else {
                            s.remove(name);
                        }
                    }
                }
                S::If { arms, alternative } => {
                    let prior = self.conditional;
                    let mut paths = Vec::new();
                    let mut fallback = true;
                    for (test, arm) in arms {
                        let truth = self.expr(test, s).boolean();
                        if self.in_loop == 0
                            && self.calls.is_empty()
                            && let Some(known) = truth
                        {
                            self.report.warn(
                                test.position,
                                "constant-condition",
                                format!("condition is always {known}"),
                            );
                        }
                        if truth != Some(false) {
                            let mut branch = s.clone();
                            refine(test, true, &mut branch);
                            let was = self.conditional;
                            self.conditional |= truth.is_none();
                            let exit = self.block(arm, &mut branch);
                            paths.push((exit, branch, self.conditional));
                            self.conditional = was || truth.is_none();
                        }
                        if truth == Some(true) {
                            fallback = false;
                            break;
                        }
                        refine(test, false, s);
                    }
                    if fallback {
                        let exit = self.block(alternative, s);
                        paths.push((exit, std::mem::take(s), self.conditional));
                    }
                    if paths.len() == 1 {
                        let (exit, branch, cond) = paths.pop().unwrap();
                        *s = branch;
                        self.conditional = cond;
                        if !matches!(exit, Exit::Next) {
                            return exit;
                        }
                    } else {
                        // A break or continue on just one path invalidates the
                        // concrete trip count of the enclosing loop.
                        if paths.iter().any(|(e, _, _)| {
                            matches!(e, Exit::Break | Exit::Continue | Exit::Unknown)
                        }) {
                            s.clear();
                            self.conditional = true;
                            return Exit::Unknown;
                        }
                        self.conditional =
                            prior || paths.iter().any(|(e, _, _)| !matches!(e, Exit::Next));
                        let mut live = paths
                            .into_iter()
                            .filter_map(|(e, env, _)| matches!(e, Exit::Next).then_some(env));
                        let Some(first) = live.next() else {
                            return Exit::Return(V::Unknown);
                        };
                        *s = first;
                        for other in live {
                            merge(s, &other);
                        }
                    }
                }
                S::For {
                    symbol,
                    iterable,
                    end,
                    body,
                    ..
                } => {
                    let start = self.expr(iterable, s);
                    let seq = if let Some(stop) = end {
                        match (start.number(), self.expr(stop, s).number()) {
                            (Some(a), Some(b)) => V::Range(a, b, 1),
                            _ => V::Unknown,
                        }
                    } else {
                        start
                    };
                    if seq.length() == Some(0) {
                        if self.in_loop == 0 {
                            self.report
                                .warn(at, "empty-loop", "this loop has no iterations");
                        }
                        continue;
                    }
                    if let V::Range(first, _, step) = seq {
                        let count = seq.length().unwrap();
                        self.in_loop += 1;
                        let mut result = Exit::Next;
                        for i in 0..count.min(4096) {
                            if self.fuel == 0 && (self.in_loop > 0 || !self.calls.is_empty()) {
                                result = Exit::Unknown;
                                break;
                            }
                            self.fuel -= 1;
                            s.insert(symbol.clone(), V::int(first + i * step));
                            result = self.block(body, s);
                            if !matches!(result, Exit::Next | Exit::Continue) {
                                break;
                            }
                        }
                        self.in_loop -= 1;
                        match result {
                            Exit::Return(_) => return result,
                            Exit::Break => {}
                            Exit::Unknown => {
                                s.clear();
                                self.conditional = true;
                            }
                            _ if count > 4096 => {
                                s.clear();
                                self.conditional = true;
                            }
                            _ => {}
                        }
                    } else {
                        self.uncertain(body, s);
                    }
                }
                S::While { condition, body } => {
                    let mut first = true;
                    self.in_loop += 1;
                    let mut result = Exit::Next;
                    loop {
                        if self.fuel == 0 && (self.in_loop > 0 || !self.calls.is_empty()) {
                            result = Exit::Unknown;
                            break;
                        }
                        self.fuel -= 1;
                        match self.expr(condition, s).boolean() {
                            Some(false) => {
                                if first && self.calls.is_empty() && self.in_loop == 1 {
                                    self.report.warn(
                                        at,
                                        "empty-loop",
                                        "the initial condition is false",
                                    );
                                }
                                break;
                            }
                            None => {
                                let mut branch = s.clone();
                                refine(condition, true, &mut branch);
                                self.uncertain(body, &mut branch);
                                result = Exit::Unknown;
                                break;
                            }
                            Some(true) => {}
                        }
                        first = false;
                        result = self.block(body, s);
                        if !matches!(result, Exit::Next | Exit::Continue) {
                            break;
                        }
                    }
                    self.in_loop -= 1;
                    match result {
                        Exit::Return(_) => return result,
                        Exit::Unknown => {
                            s.clear();
                            self.conditional = true;
                        }
                        _ => {}
                    }
                }
                S::Try(body, catches) => {
                    self.uncertain(body, s);
                    for c in catches {
                        self.uncertain(&c.body, s);
                    }
                }
                S::Match(subject, arms) => {
                    self.expr(subject, s);
                    for arm in arms {
                        let mut branch = s.clone();
                        self.conditional = true;
                        if let Some(g) = &arm.guard {
                            self.expr(g, &mut branch);
                        }
                        self.block(&arm.body, &mut branch);
                    }
                    s.clear();
                }
            }
        }
        Exit::Next
    }
    fn uncertain(&mut self, body: &[Statement], s: &mut State) {
        self.conditional = true;
        self.block(body, &mut s.clone());
        s.clear();
    }
}
