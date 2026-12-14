use std::collections::{BTreeMap, BTreeSet};

use crate::{
    ir::{Expression, ExpressionKind as E, Literal, Statement, StatementKind as S, Type},
    semantics::constants,
};

pub(super) type Facts = BTreeMap<String, Known>;

#[derive(Clone)]
pub(super) struct Known {
    pub ty: Type,
    pub literal: Literal,
}

pub(super) fn value(expression: &Expression, facts: &Facts) -> Option<Literal> {
    constants::checked_integer_expression(
        expression,
        facts
            .iter()
            .map(|(name, fact)| (name.as_str(), &fact.literal)),
    )
}

pub(super) fn integer(expression: &Expression, facts: &Facts) -> Option<i128> {
    match value(expression, facts)? {
        Literal::Integer(value) => Some(value),
        _ => None,
    }
}

pub(super) fn boolean(expression: &Expression, facts: &Facts) -> Option<bool> {
    match value(expression, facts)? {
        Literal::Boolean(value) => Some(value),
        _ => None,
    }
}

pub(super) fn record(facts: &mut Facts, name: &str, expression: &Expression) {
    if let Some(literal) = value(expression, facts) {
        facts.insert(
            name.to_owned(),
            Known {
                ty: expression.ty,
                literal,
            },
        );
    } else {
        facts.remove(name);
    }
}

pub(super) struct Progression {
    next: i128,
    stop: i128,
    step: i128,
    ty: Type,
}

impl Progression {
    pub fn bounds(&self) -> Option<(i128, i128)> {
        if self.step > 0 && self.next < self.stop {
            Some((self.next, self.stop - 1))
        } else if self.step < 0 && self.next > self.stop {
            Some((self.stop + 1, self.next))
        } else {
            None
        }
    }

    fn next(&mut self) -> Option<Known> {
        if self.step > 0 && self.next < self.stop || self.step < 0 && self.next > self.stop {
            let item = Known {
                ty: self.ty,
                literal: Literal::Integer(self.next),
            };
            self.next += self.step;
            Some(item)
        } else {
            None
        }
    }
}

pub(super) fn progression(
    start: &Expression,
    end: Option<&Expression>,
    facts: &Facts,
) -> Option<Progression> {
    if let Some(end) = end {
        return Some(Progression {
            next: integer(start, facts)?,
            stop: integer(end, facts)?,
            step: 1,
            ty: start.ty,
        });
    }
    let E::Range(arguments) = &start.kind else {
        return None;
    };
    let (next, stop, step) = match arguments.as_slice() {
        [stop] => (0, integer(stop, facts)?, 1),
        [start, stop] => (integer(start, facts)?, integer(stop, facts)?, 1),
        [start, stop, step] => (
            integer(start, facts)?,
            integer(stop, facts)?,
            integer(step, facts)?,
        ),
        _ => return None,
    };
    (step != 0).then_some(Progression {
        next,
        stop,
        step,
        ty: Type::INT,
    })
}

enum Control {
    Next,
    Break,
    Continue,
}

struct Interpreter {
    facts: Facts,
    written: BTreeSet<String>,
    remaining: u32,
}

impl Interpreter {
    fn step(&mut self) -> Option<()> {
        self.remaining = self.remaining.checked_sub(1)?;
        Some(())
    }

    fn block(&mut self, statements: &[Statement]) -> Option<Control> {
        for statement in statements {
            match self.statement(&statement.kind)? {
                Control::Next => {}
                exit => return Some(exit),
            }
        }
        Some(Control::Next)
    }

    fn statement(&mut self, statement: &S) -> Option<Control> {
        self.step()?;
        match statement {
            S::Bind {
                symbol,
                value: expr,
                global: false,
                shared: false,
                ..
            } => {
                let literal = value(expr, &self.facts)?;
                self.facts.insert(
                    symbol.clone(),
                    Known {
                        ty: expr.ty,
                        literal,
                    },
                );
            }
            S::Assign {
                symbol,
                value: expr,
            } => {
                self.facts.get(symbol)?;
                let literal = value(expr, &self.facts)?;
                self.facts.insert(
                    symbol.clone(),
                    Known {
                        ty: expr.ty,
                        literal,
                    },
                );
                self.written.insert(symbol.clone());
            }
            S::Discard(expr) => {
                value(expr, &self.facts)?;
            }
            S::If { arms, alternative } => {
                for (condition, inner) in arms {
                    if boolean(condition, &self.facts)? {
                        return self.block(inner);
                    }
                }
                return self.block(alternative);
            }
            S::While { condition, body } => {
                while boolean(condition, &self.facts)? {
                    self.step()?;
                    if matches!(self.block(body)?, Control::Break) {
                        break;
                    }
                }
            }
            S::For {
                pair: None,
                symbol,
                iterable,
                end,
                body,
            } => {
                let mut sequence = progression(iterable, end.as_ref(), &self.facts)?;
                while let Some(item) = sequence.next() {
                    self.step()?;
                    self.facts.insert(symbol.clone(), item);
                    if matches!(self.block(body)?, Control::Break) {
                        break;
                    }
                }
                self.facts.remove(symbol);
            }
            S::Break => return Some(Control::Break),
            S::Continue => return Some(Control::Continue),
            // Unknown values, resources, calls, and all possible errors block speculative evaluation.
            _ => return None,
        }
        Some(Control::Next)
    }
}

pub(super) fn simulate(statement: &S, original: &Facts) -> Option<Facts> {
    let mut interpreter = Interpreter {
        facts: original.clone(),
        written: BTreeSet::new(),
        remaining: 4096,
    };
    interpreter.statement(statement)?;
    Some(
        interpreter
            .written
            .into_iter()
            .filter(|name| original.contains_key(name))
            .filter_map(|name| Some((name.clone(), interpreter.facts.remove(&name)?)))
            .collect(),
    )
}
