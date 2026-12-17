use std::collections::{HashMap, HashSet};

use crate::{
    diagnostics::{Diagnostic, Position},
    ir::{
        Expression, ExpressionKind as E, Function, Pattern, PatternPayload, Statement,
        StatementKind as S, Type, UseMode,
    },
};

use super::{
    borrowed, exclusive,
    walk::{self, Modes},
};

type Live = HashSet<String>;
type Views = HashMap<String, HashSet<Origin>>;

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(super) enum Origin {
    Static,
    Owner(String),
    Parameter(usize),
    Unknown,
}

#[derive(Clone, Copy)]
pub(super) struct Input<'a> {
    pub modes: &'a Modes,
    pub returns: &'a HashMap<String, Vec<Origin>>,
}

#[derive(Clone, Default, PartialEq, Eq)]
struct State {
    moved: HashMap<String, Position>,
    uninitialized: HashSet<String>,
    views: Views,
    mutable: HashSet<String>,
    writable_views: HashSet<String>,
    exits: bool,
}

impl State {
    fn join(states: impl IntoIterator<Item = Self>) -> Self {
        let mut output = Self {
            exits: true,
            ..Self::default()
        };
        for state in states.into_iter().filter(|state| !state.exits) {
            output.exits = false;
            for (name, position) in state.moved {
                let older = output.moved.entry(name).or_insert(position);
                if (position.line, position.column) < (older.line, older.column) {
                    *older = position;
                }
            }
            output.mutable.extend(state.mutable);
            output.uninitialized.extend(state.uninitialized);
            output.writable_views.extend(state.writable_views);
            for (name, owners) in state.views {
                output.views.entry(name).or_default().extend(owners);
            }
        }
        output
    }
}

struct Flow<'a> {
    input: Input<'a>,
    verify: bool,
    parameters: HashMap<&'a str, usize>,
    returning: HashSet<Origin>,
    loops: Vec<Edges>,
    handlers: Vec<Vec<State>>,
}

#[derive(Default)]
struct Edges {
    breaks: Vec<State>,
    repeats: Vec<State>,
}

pub(super) fn origins(function: &Function, input: Input<'_>) -> HashSet<Origin> {
    run(Some(function), &function.body, input, false).unwrap()
}

pub(super) fn verify(
    function: Option<&Function>,
    body: &[Statement],
    input: Input<'_>,
) -> Result<HashSet<Origin>, Diagnostic> {
    run(function, body, input, true)
}

fn run(
    function: Option<&Function>,
    body: &[Statement],
    input: Input<'_>,
    verify: bool,
) -> Result<HashSet<Origin>, Diagnostic> {
    let mut state = State::default();
    let mut flow = Flow {
        input,
        verify,
        parameters: HashMap::new(),
        returning: HashSet::new(),
        loops: Vec::new(),
        handlers: Vec::new(),
    };
    if let Some(function) = function {
        for (index, (symbol, ty)) in function.parameters.iter().enumerate() {
            flow.parameters.insert(symbol.as_str(), index);
            if borrowed(*ty) {
                state
                    .views
                    .insert(symbol.clone(), HashSet::from([Origin::Parameter(index)]));
            }
            if ty.owned() {
                state.mutable.insert(symbol.clone());
            }
        }
    }
    flow.block(body, &mut state, &Live::new())?;
    Ok(flow.returning)
}

impl Flow<'_> {
    fn block(
        &mut self,
        body: &[Statement],
        state: &mut State,
        after: &Live,
    ) -> Result<(), Diagnostic> {
        let mut live = after.clone();
        let mut later = Vec::with_capacity(body.len());
        for statement in body.iter().rev() {
            later.push(live.clone());
            if let S::Bind { symbol, .. } | S::Assign { symbol, .. } = &statement.kind {
                live.remove(symbol);
            }
            walk::block(
                std::slice::from_ref(statement),
                self.input.modes,
                &mut |value, _| {
                    if let E::Load(name) = &value.kind {
                        live.insert(name.clone());
                    }
                },
            );
        }
        for (statement, later) in body.iter().zip(later.iter().rev()) {
            if state.exits {
                break;
            }
            self.statement(statement, state, later)?;
        }
        if self.verify && !state.exits {
            for statement in body {
                if let S::Bind { symbol, value, .. } = &statement.kind
                    && (value.ty.linear()
                        || matches!(value.ty, Type::Fixed(..))
                        || exclusive(value.ty))
                    && state.views.iter().any(|(view, origins)| {
                        after.contains(view) && overlaps(symbol, origins, &state.views)
                    })
                {
                    return Err(Diagnostic::new(
                        value.position,
                        "a view cannot outlive its local owner",
                    ));
                }
            }
        }
        Ok(())
    }

    fn statement(
        &mut self,
        statement: &Statement,
        state: &mut State,
        after: &Live,
    ) -> Result<(), Diagnostic> {
        use UseMode::*;
        match &statement.kind {
            S::Bind {
                symbol,
                mutable,
                value,
                ..
            } => {
                self.expression(value, Consume, state, after, &[])?;
                if *mutable {
                    state.mutable.insert(symbol.clone());
                }
                self.save_view(state, symbol, value);
            }
            S::Declare { symbol, .. } => {
                state.mutable.insert(symbol.clone());
                state.uninitialized.insert(symbol.clone());
            }
            S::PutField(place, value) => {
                self.expression(value, Consume, state, after, &[])?;
                self.check_static_payload(value, state)?;
                self.expression(place, Modify, state, after, &[])?;
            }
            S::Assign { symbol, value } => {
                self.expression(value, Consume, state, after, &[])?;
                if value.ty.linear() || matches!(value.ty, Type::Fixed(..)) || exclusive(value.ty) {
                    self.check_loan(symbol, value.position, state, after, &[], Modify)?;
                }
                state.moved.remove(symbol);
                state.uninitialized.remove(symbol);
                self.save_view(state, symbol, value);
            }
            S::AssignIndex {
                owner,
                index,
                value,
                previous,
            } => {
                let key_mode = if previous.is_none() && matches!(owner.ty, Type::Dictionary(..)) {
                    Consume
                } else {
                    Read
                };
                self.expression(index, key_mode, state, after, &[])?;
                let mut held = Vec::new();
                if let E::Load(name) = &owner.kind {
                    held.push((name.clone(), Read));
                }
                if previous.is_some() && matches!(index.ty, Type::Str | Type::String) {
                    held.extend(self.origin(index, state).into_iter().filter_map(|origin| {
                        if let Origin::Owner(name) = origin {
                            Some((name, Read))
                        } else {
                            None
                        }
                    }));
                }
                self.expression(value, Consume, state, after, &held)?;
                self.expression(owner, Modify, state, after, &[])?;
            }
            S::Return(value) => {
                if let Some(value) = value {
                    self.expression(value, Consume, state, after, &[])?;
                    if borrowed(value.ty) {
                        for origin in self.origin(value, state) {
                            self.returning.insert(match origin {
                                Origin::Owner(name)
                                    if self.parameters.contains_key(name.as_str()) =>
                                {
                                    Origin::Parameter(self.parameters[name.as_str()])
                                }
                                origin => origin,
                            });
                        }
                    }
                }
                state.exits = true;
            }
            S::Throw(value) => {
                self.expression(value, Consume, state, after, &[])?;
                self.error_edge(state);
                state.exits = true;
            }
            S::Discard(value) => self.expression(value, Read, state, after, &[])?,
            S::If { arms, alternative } => {
                let mut next = state.clone();
                let mut branches = Vec::new();
                for (condition, inner) in arms {
                    let mut condition_live = after.clone();
                    walk::block(inner, self.input.modes, &mut |value, _| {
                        collect(value, &mut condition_live)
                    });
                    self.expression(condition, Read, &mut next, &condition_live, &[])?;
                    let mut branch = next.clone();
                    self.block(inner, &mut branch, after)?;
                    branches.push(branch);
                }
                self.block(alternative, &mut next, after)?;
                branches.push(next);
                *state = State::join(branches);
            }
            S::While { condition, body } => self.loop_body(Some(condition), body, state, after)?,
            S::For {
                symbol,
                pair,
                iterable,
                end,
                body,
                ..
            } => {
                self.expression(
                    iterable,
                    if iterable.ty == Type::TextSplit {
                        Consume
                    } else {
                        Read
                    },
                    state,
                    after,
                    &[],
                )?;
                if let Some(end) = end {
                    self.expression(end, Read, state, after, &[])?;
                }
                let mut live = after.clone();
                if borrowed(iterable.ty)
                    || iterable.ty.owned()
                    || matches!(iterable.ty, Type::Fixed(..))
                {
                    let origins = self.origin(iterable, state);
                    state.views.insert(symbol.clone(), origins.clone());
                    if let Some(other) = pair {
                        state.views.insert(other.clone(), origins.clone());
                    }
                    if !iterable.ty.owned()
                        && !matches!(iterable.ty, Type::Fixed(..))
                        && let E::Load(name) = &iterable.kind
                    {
                        live.insert(name.clone());
                    } else {
                        let iterator = format!(
                            "#iterator:{}:{}",
                            iterable.position.line, iterable.position.column
                        );
                        state.views.insert(iterator.clone(), origins);
                        live.insert(iterator);
                    }
                }
                self.loop_body(None, body, state, &live)?;
            }
            S::Try(body, catches) => {
                self.handlers.push(Vec::new());
                let mut normal = state.clone();
                let mut live = after.clone();
                for catch in catches {
                    walk::block(&catch.body, self.input.modes, &mut |value, _| {
                        collect(value, &mut live)
                    });
                }
                self.block(body, &mut normal, &live)?;
                let error_state = State::join(self.handlers.pop().unwrap());
                let mut paths = vec![normal];
                for catch in catches {
                    let mut branch = error_state.clone();
                    self.block(&catch.body, &mut branch, after)?;
                    paths.push(branch);
                }
                if catches.last().is_some_and(|catch| catch.ty.is_some()) && !error_state.exits {
                    self.error_edge(&error_state);
                }
                *state = State::join(paths);
            }
            S::Match(value, arms) => {
                self.expression(
                    value,
                    if exclusive(value.ty) || crate::ir::match_moves(value.ty, arms) {
                        Consume
                    } else {
                        Read
                    },
                    state,
                    after,
                    &[],
                )?;
                let origins = self.origin(value, state);
                let mut paths = Vec::new();
                for arm in arms {
                    let mut branch = state.clone();
                    match &arm.pattern {
                        Pattern::Binding(name) if borrowed(value.ty) => {
                            branch.views.insert(name.clone(), origins.clone());
                        }
                        Pattern::Tag(_, Some(PatternPayload::Binding(name)))
                            if borrowed(value.ty) =>
                        {
                            branch.views.insert(name.clone(), origins.clone());
                        }
                        Pattern::Pair(symbols)
                        | Pattern::Tag(_, Some(PatternPayload::Pair(symbols))) => {
                            for symbol in symbols {
                                branch.views.insert(symbol.clone(), origins.clone());
                                if exclusive(value.ty) {
                                    branch.writable_views.insert(symbol.clone());
                                }
                            }
                        }
                        _ => {}
                    }
                    if let Some(guard) = &arm.guard {
                        self.expression(guard, Read, &mut branch, after, &[])?;
                    }
                    self.block(&arm.body, &mut branch, after)?;
                    paths.push(branch);
                }
                *state = State::join(paths);
            }
            S::Break | S::Continue => {
                let loop_edges = self.loops.last_mut().unwrap();
                if matches!(statement.kind, S::Break) {
                    loop_edges.breaks.push(state.clone());
                } else {
                    loop_edges.repeats.push(state.clone());
                }
                state.exits = true;
            }
        }
        Ok(())
    }

    fn loop_body(
        &mut self,
        condition: Option<&Expression>,
        body: &[Statement],
        state: &mut State,
        after: &Live,
    ) -> Result<(), Diagnostic> {
        let initial = state.clone();
        let mut head = initial.clone();
        let mut live = after.clone();
        walk::block(body, self.input.modes, &mut |value, _| {
            collect(value, &mut live)
        });
        if let Some(condition) = condition {
            walk::expression(
                condition,
                UseMode::Read,
                self.input.modes,
                &mut |value, _| collect(value, &mut live),
            );
        }
        loop {
            let mut entering = head.clone();
            if let Some(condition) = condition {
                self.expression(condition, UseMode::Read, &mut entering, &live, &[])?;
            }
            let mut iteration = entering.clone();
            self.loops.push(Edges::default());
            self.block(body, &mut iteration, &live)?;
            let mut edges = self.loops.pop().unwrap();
            edges.repeats.extend([initial.clone(), iteration]);
            let repeat = State::join(edges.repeats);
            if repeat == head {
                *state = State::join(std::iter::once(entering).chain(edges.breaks));
                break;
            }
            head = repeat;
        }
        Ok(())
    }

    fn save_view(&self, state: &mut State, name: &str, value: &Expression) {
        if borrowed(value.ty) {
            state
                .views
                .insert(name.to_owned(), self.origin(value, state));
        }
        if exclusive(value.ty) {
            state.writable_views.insert(name.to_owned());
        } else {
            state.writable_views.remove(name);
        }
    }

    fn origin(&self, value: &Expression, state: &State) -> HashSet<Origin> {
        match &value.kind {
            E::TextView(owner) | E::ArrayView(owner) | E::Split(owner, _, _) => match &owner.kind {
                E::Load(name) => HashSet::from([Origin::Owner(name.clone())]),
                E::Global(_) => HashSet::from([Origin::Static]),
                E::Field(..) => self.origin(owner, state),
                _ => HashSet::from([Origin::Unknown]),
            },
            E::DynReceiver(value, _)
            | E::Field(value, _)
            | E::BorrowClass(value)
            | E::RefValue(value)
            | E::Propagate(value) => self.origin(value, state),
            E::Construct(_, Some(source)) if matches!(value.ty, Type::ClassRef(..)) => {
                self.origin(source, state)
            }
            E::Null => HashSet::from([Origin::Static]),
            E::Native(crate::ir::Native::Trim | crate::ir::Native::Split, args, _) => args
                .iter()
                .flat_map(|arg| self.origin(arg, state))
                .collect(),
            E::Collection(
                owner,
                crate::ir::CollectionOp::Keys
                | crate::ir::CollectionOp::Values
                | crate::ir::CollectionOp::Items,
                _,
            )
            | E::RangeIndex(owner, _)
                if borrowed(value.ty) =>
            {
                if let E::Load(name) = &owner.kind {
                    HashSet::from([Origin::Owner(name.clone())])
                } else {
                    self.origin(owner, state)
                }
            }
            E::Load(name) if value.ty.owned() || matches!(value.ty, Type::Fixed(..)) => {
                HashSet::from([Origin::Owner(name.clone())])
            }
            E::Load(name) => state
                .views
                .get(name)
                .cloned()
                .unwrap_or_else(|| HashSet::from([Origin::Static])),
            E::Literal(_) | E::Global(_) => HashSet::from([Origin::Static]),
            E::Select { yes, no, .. } => {
                let mut origins = self.origin(yes, state);
                origins.extend(self.origin(no, state));
                origins
            }
            E::Call {
                symbol,
                evaluated,
                fixed,
                ..
            } => {
                let Some(origins) = self
                    .input
                    .returns
                    .get(symbol)
                    .filter(|origins| !origins.is_empty())
                else {
                    return HashSet::from([Origin::Unknown]);
                };
                origins
                    .iter()
                    .flat_map(|origin| {
                        let Origin::Parameter(index) = origin else {
                            return HashSet::from([origin.clone()]);
                        };
                        if let Some(saved) = fixed.get(*index)
                            && let E::Load(name) = &saved.kind
                            && let Some((_, argument)) =
                                evaluated.iter().find(|(temporary, _)| temporary == name)
                        {
                            return self.origin(argument, state);
                        }
                        HashSet::from([Origin::Static])
                    })
                    .collect()
            }
            E::Scoped {
                temporary,
                argument,
                body,
            } => {
                let mut inner = state.clone();
                inner
                    .views
                    .insert(temporary.clone(), self.origin(argument, state));
                self.origin(body, &inner)
            }
            _ => HashSet::from([Origin::Unknown]),
        }
    }

    fn expression(
        &mut self,
        value: &Expression,
        mode: UseMode,
        state: &mut State,
        after: &Live,
        held: &[(String, UseMode)],
    ) -> Result<(), Diagnostic> {
        use UseMode::*;
        if self.verify
            && let E::Load(name) = &value.kind
            && state.uninitialized.contains(name)
        {
            return Err(Diagnostic::new(
                value.position,
                "field is not initialized on every constructor path",
            ));
        }

        match &value.kind {
            E::Load(name)
                if value.ty.linear()
                    || matches!(value.ty, Type::Fixed(..))
                    || exclusive(value.ty) =>
            {
                if self.verify {
                    if let Some(&moved) = state.moved.get(name) {
                        return Err(Diagnostic::new(
                            value.position,
                            format!("use of a moved {}", value.ty),
                        )
                        .with_note(moved, "ownership moved here"));
                    }
                    if mode == Modify && !state.mutable.contains(name) && !exclusive(value.ty) {
                        return Err(Diagnostic::new(
                            value.position,
                            format!("modifying this value needs a mutable {} binding", value.ty),
                        ));
                    }
                    self.check_loan(name, value.position, state, after, held, mode)?;
                }
                if mode == Consume && (value.ty.linear() || exclusive(value.ty)) {
                    state.moved.insert(name.clone(), value.position);
                }
            }
            E::Load(_) if borrowed(value.ty) => {
                if self.verify
                    && self.origin(value, state).iter().any(|origin| match origin {
                        Origin::Owner(name) => held
                            .iter()
                            .any(|(owner, mode)| owner == name && *mode == Modify),
                        _ => false,
                    })
                {
                    return Err(Diagnostic::new(
                        value.position,
                        "view overlaps an exclusive loan",
                    ));
                }
            }
            E::Call {
                symbol,
                mode: call_mode,
                evaluated,
                fixed,
                ..
            } => {
                let mut held = held.to_vec();
                for (mode, argument) in
                    walk::arguments(symbol, *call_mode, evaluated, fixed, self.input.modes)
                {
                    self.expression(argument, mode, state, after, &held)?;
                    if mode != Consume && (argument.ty.owned() || borrowed(argument.ty)) {
                        for origin in self.origin(argument, state) {
                            if let Origin::Owner(owner) = origin {
                                held.push((owner, mode));
                            }
                        }
                    }
                }
                if self.verify
                    && borrowed(value.ty)
                    && self.origin(value, state).contains(&Origin::Unknown)
                    && evaluated.iter().any(|(_, argument)| {
                        argument.ty.owned() && !matches!(argument.kind, E::Load(_))
                    })
                {
                    return Err(Diagnostic::new(
                        value.position,
                        "a returned text view requires a named owner",
                    ));
                }
                self.error_edge(state);
            }
            E::Foreign { args, modes, .. } => {
                let mut held = held.to_vec();
                for (argument, (_, mode)) in args.iter().zip(modes) {
                    self.expression(argument, *mode, state, after, &held)?;
                    if *mode != Consume && (argument.ty.owned() || borrowed(argument.ty)) {
                        for origin in self.origin(argument, state) {
                            if let Origin::Owner(owner) = origin {
                                held.push((owner, *mode));
                            }
                        }
                    }
                }
            }
            E::RefValue(owner) | E::DynReceiver(owner, _)
                if mode != Read && matches!(value.ty, Type::Class(_)) =>
            {
                if self.verify {
                    return Err(Diagnostic::new(
                        value.position,
                        "a shared class reference cannot modify or consume its owner",
                    ));
                }
                self.expression(owner, Read, state, after, held)?;
            }
            E::Assemble(_, fields) => {
                for (_, item) in fields {
                    self.expression(item, Consume, state, after, held)?;
                    self.check_static_payload(item, state)?;
                }
            }
            E::TextAppend(owner, suffix) => {
                self.expression(owner, Modify, state, after, held)?;
                let mut held = held.to_vec();
                for origin in self.origin(owner, state) {
                    if let Origin::Owner(owner) = origin {
                        held.push((owner, Modify));
                    }
                }
                self.expression(suffix, Read, state, after, &held)?;
            }
            E::Select { condition, yes, no } => {
                self.expression(condition, Read, state, after, held)?;
                let mut other = state.clone();
                self.expression(yes, mode, state, after, held)?;
                self.expression(no, mode, &mut other, after, held)?;
                *state = State::join([state.clone(), other]);
            }
            E::Scoped {
                argument,
                body,
                temporary,
            } => {
                self.expression(argument, Consume, state, after, held)?;
                if borrowed(argument.ty) {
                    state
                        .views
                        .insert(temporary.clone(), self.origin(argument, state));
                }
                self.expression(body, mode, state, after, held)?;
            }
            E::Construct(_, Some(payload)) => {
                self.expression(payload, Consume, state, after, held)?;
                if !matches!(value.ty, Type::ClassRef(..)) {
                    self.check_static_payload(payload, state)?;
                }
            }
            E::Dictionary(pairs) => {
                for (key, item) in pairs {
                    self.expression(key, Consume, state, after, held)?;
                    self.expression(item, Consume, state, after, held)?;
                    self.check_static_payload(item, state)?;
                }
            }
            E::PackVariant(value) => {
                self.expression(value, Consume, state, after, held)?;
                self.check_static_payload(value, state)?;
            }
            E::Fixed(items) | E::Array(items) | E::EnumValue(_, _, items) => {
                for item in items {
                    self.expression(item, Consume, state, after, held)?;
                    self.check_static_payload(item, state)?;
                }
            }
            _ => {
                let mut status = Ok(());
                walk::direct(value, mode, self.input.modes, |child, mode| {
                    if status.is_ok() {
                        status = self.expression(child, mode, state, after, held);
                    }
                });
                status?;
                if matches!(value.kind, E::Propagate(_)) {
                    self.error_edge(state);
                }
            }
        }
        Ok(())
    }

    fn check_loan(
        &self,
        name: &str,
        position: Position,
        state: &State,
        after: &Live,
        held: &[(String, UseMode)],
        mode: UseMode,
    ) -> Result<(), Diagnostic> {
        let deferred = held.iter().any(|(owner, loan)| {
            owner == name && (mode != UseMode::Read || *loan == UseMode::Modify)
        });
        let live_view = state.views.iter().any(|(view, origins)| {
            after.contains(view)
                && (mode != UseMode::Read || state.writable_views.contains(view))
                && overlaps(name, origins, &state.views)
        });
        if self.verify && (deferred || live_view) {
            return Err(Diagnostic::new(
                position,
                "access conflicts with a live view of this owner",
            )
            .with_help("use the view before moving or modifying its owner"));
        }
        Ok(())
    }

    fn check_static_payload(&self, value: &Expression, state: &State) -> Result<(), Diagnostic> {
        if self.verify
            && borrowed(value.ty)
            && self
                .origin(value, state)
                .iter()
                .any(|origin| *origin != Origin::Static)
        {
            return Err(Diagnostic::new(
                value.position,
                "borrowed payloads require a static origin in this release",
            ));
        }
        Ok(())
    }

    fn error_edge(&mut self, state: &State) {
        if let Some(handler) = self.handlers.last_mut() {
            handler.push(state.clone());
        }
    }
}

fn overlaps(owner: &str, origins: &HashSet<Origin>, views: &Views) -> bool {
    let mut pending = vec![origins];
    let mut visited = HashSet::new();
    while let Some(origins) = pending.pop() {
        for origin in origins {
            if let Origin::Owner(name) = origin {
                if name == owner {
                    return true;
                }
                if visited.insert(name)
                    && let Some(parent) = views.get(name)
                {
                    pending.push(parent);
                }
            }
        }
    }
    false
}

fn collect(value: &Expression, live: &mut Live) {
    if let E::Load(name) = &value.kind {
        live.insert(name.clone());
    }
}
