mod classes;
mod cli_app;
mod collections;
mod concurrency;
pub(crate) mod constants;
mod effects;
mod enums;
mod expression;
mod flow;
mod foreign;
mod functions;
mod generics;
mod library;
mod nested;
mod ownership;
pub(crate) use ownership::visit;

use std::collections::HashMap;

use crate::{
    diagnostics::{Diagnostic, Position},
    ir::{self, Expression, ExpressionKind, Literal, Type},
    syntax::ast,
};

pub fn check(
    mut program: ast::Program,
    foreign: &crate::interop::Catalog,
    contracts: bool,
) -> Result<ir::Program, Diagnostic> {
    let classes = classes::Classes::prepare(&program.classes, &mut program.functions)?;
    generics::check_templates(&program.functions)?;
    let cli_declarations = cli_app::declarations(&mut program.functions);
    let mut checker = Checker {
        contracts,
        foreign,
        result: program.result,
        classes: &classes,
        member: None,
        nested: Vec::new(),
        nested_bodies: Default::default(),
        present_refs: Default::default(),
        dynamic_calls: Default::default(),
        scopes: vec![HashMap::new()],
        macros: program
            .macros
            .iter()
            .map(|definition| (definition.name.as_str(), definition))
            .collect(),
        next_symbol: 0,
        folded_reads: Default::default(),
        loops: 0,
        ended_bindings: HashMap::new(),
        functions: functions::register(&program.functions)?,
        enums: program.enums.iter().map(|item| (item.id, item)).collect(),
        constructors: enums::constructors(&program.enums),
        pending: Vec::new(),
        substitutions: Vec::new(),
        module_initializers: true,
        entry: false,
        asynchronous: false,
        cli_app: None,
        cli_declarations: &cli_declarations,
    };
    let (globals, _) = checker.statements(&program.globals, true)?;
    checker.module_initializers = false;
    let mut functions = checker.function_bodies(&program.functions)?;
    checker.entry = true;
    checker.result = program.result;
    let (mut body, returns) = if program.script {
        checker.statements(&program.body, true)?
    } else {
        checker.block(&program.body, true)?
    };
    if program.result == Type::INT && !returns {
        return Err(Diagnostic::new(
            program.position,
            "main can finish without returning an int",
        ));
    }
    checker.entry = false;
    checker.specialized_bodies(&program.functions, &mut functions)?;
    for (id, function) in program.functions.iter().enumerate() {
        if checker.dynamic_calls.contains(&function.name) {
            functions.push(checker.lower_function(function, format!("fn_{id}"))?);
        }
    }
    functions.append(&mut checker.nested_bodies.borrow_mut());
    if contracts {
        for function in &mut functions {
            crate::verification::invariants::instrument(&mut function.body);
        }
        crate::verification::invariants::instrument(&mut body);
    }
    effects::infer(&mut functions);
    ownership::check(&mut functions, &globals, &mut body)?;
    classes.check_contracts(&program.functions, &functions)?;
    let program = ir::Program {
        folded_reads: checker.folded_reads.take(),
        result: program.result,
        globals,
        functions,
        enums: enums::lower(&program.enums),
        classes: classes.ir(),
        body,
        cli_app: checker.cli_app,
    };
    Ok(program)
}

#[derive(Clone)]
struct Binding {
    declared: Type,
    mutable: bool,
    symbol: String,
    position: Position,
    constant: Option<Literal>,
    global: bool,
    parameter: bool,
}

#[derive(Clone)]
struct Checker<'a> {
    contracts: bool,
    foreign: &'a crate::interop::Catalog,
    classes: &'a classes::Classes,
    member: Option<(usize, Option<String>)>,
    nested: Vec<nested::Local>,
    nested_bodies: std::rc::Rc<std::cell::RefCell<Vec<ir::Function>>>,
    present_refs: std::collections::HashSet<String>,
    dynamic_calls: std::collections::HashSet<String>,
    result: Type,
    scopes: Vec<HashMap<String, Binding>>,
    ended_bindings: HashMap<String, Position>,
    macros: HashMap<&'a str, &'a ast::Macro>,
    next_symbol: usize,
    folded_reads: std::rc::Rc<std::cell::RefCell<std::collections::HashSet<String>>>,
    loops: usize,
    functions: functions::Overloads<'a>,
    enums: HashMap<usize, &'a ast::Enumeration>,
    constructors: HashMap<String, (usize, usize)>,
    pending: Vec<(usize, Vec<Type>)>,
    substitutions: Vec<Type>,
    module_initializers: bool,
    entry: bool,
    asynchronous: bool,
    cli_app: Option<ir::CliApp>,
    cli_declarations: &'a [ast::Statement],
}

impl Checker<'_> {
    fn block(
        &mut self,
        body: &[ast::Statement],
        guaranteed: bool,
    ) -> Result<(Vec<ir::Statement>, bool), Diagnostic> {
        self.scopes.push(HashMap::new());
        let result = self.statements(body, guaranteed);
        self.end_scope();
        result
    }

    fn end_scope(&mut self) {
        let depth = self.scopes.len();
        self.nested.retain(|local| local.depth < depth);
        self.ended_bindings.extend(
            self.scopes
                .pop()
                .unwrap()
                .into_iter()
                .map(|(name, binding)| (name, binding.position)),
        );
    }

    fn statements(
        &mut self,
        body: &[ast::Statement],
        guaranteed: bool,
    ) -> Result<(Vec<ir::Statement>, bool), Diagnostic> {
        let mut returns = false;
        let mut lowered = Vec::with_capacity(body.len());
        let mut next_is_guaranteed = guaranteed;
        for statement in body {
            if let ast::StatementKind::Nested(function) = &statement.kind {
                self.declare_nested(function)?;
                continue;
            }
            let (ir, exits) = self.statement(statement, next_is_guaranteed)?;
            next_is_guaranteed &= !can_interrupt_progress(statement);
            lowered.push(ir);
            returns |= exits;
        }
        Ok((lowered, returns))
    }

    fn symbol(&mut self, name: &str) -> String {
        let symbol = format!(
            "{}_{}",
            name.trim_start_matches('#').replace('.', "_"),
            self.next_symbol
        );
        self.next_symbol += 1;
        symbol
    }

    fn lookup(&self, name: &str) -> Option<&Binding> {
        self.scopes.iter().rev().find_map(|scope| scope.get(name))
    }

    fn binding(&self, name: &str, position: Position) -> Result<Binding, Diagnostic> {
        self.lookup(name).cloned().ok_or_else(|| {
            if let Some(&declaration) = self
                .ended_bindings
                .get(name)
                .filter(|declaration| declaration.line <= position.line)
            {
                Diagnostic::new(position, format!("binding '{name}' is out of scope"))
                    .with_note(
                        declaration,
                        "declared in a block that is no longer visible here",
                    )
                    .with_help(
                        "use the binding within its block or declare it in an enclosing scope",
                    )
            } else {
                Diagnostic::new(position, format!("unknown binding '{name}'")).suggest(
                    name,
                    self.scopes
                        .iter()
                        .flat_map(|scope| scope.keys().map(String::as_str)),
                )
            }
        })
    }

    fn bind(&mut self, name: &str, binding: Binding, position: Position) -> Result<(), Diagnostic> {
        if self.scopes.len() == 1 && self.macros.contains_key(name) {
            return Err(Diagnostic::new(
                position,
                format!("binding '{name}' conflicts with a macro"),
            ));
        }
        let scope = self.scopes.last_mut().unwrap();
        if let Some(previous) = scope.get(name) {
            return Err(Diagnostic::new(
                position,
                format!("duplicate binding '{name}' in the same scope"),
            )
            .with_note(previous.position, "previous declaration"));
        }
        scope.insert(name.to_owned(), binding);
        Ok(())
    }

    fn statement(
        &mut self,
        statement: &ast::Statement,
        guaranteed: bool,
    ) -> Result<(ir::Statement, bool), Diagnostic> {
        use ast::StatementKind as Source;
        use ir::StatementKind as Lowered;
        let position = statement.position;
        let mut returns = false;
        let kind = match &statement.kind {
            Source::Nested(_) => unreachable!("nested declarations are lowered by the block"),
            Source::Using(_) => unreachable!("module linker resolves using declarations"),
            Source::Bind {
                name,
                name_position,
                declared,
                mutable,
                static_value,
                value: initializer,
            } => {
                let declared = declared
                    .map(|ty| self.resolve_type(ty, position))
                    .transpose()?;
                if declared == Some(Type::Void) {
                    return Err(Diagnostic::new(position, "bindings cannot have type void"));
                }
                let mut value = self.expression(initializer, declared, guaranteed)?;
                if let Some(expected) = declared {
                    value = self.reference_conversion(value, expected)?;
                    if *mutable && expected == Type::String && value.ty == Type::Str {
                        value = Expression::new(
                            value.position,
                            Type::String,
                            ExpressionKind::OwnText(Box::new(value)),
                        );
                    }
                    require_type(initializer.position, value.ty, expected)?;
                }
                if value.ty == Type::Void {
                    return Err(Diagnostic::new(
                        value.position,
                        "a binding requires a value",
                    ));
                }
                if self.module_initializers && value.ty.linear() {
                    return Err(Diagnostic::new(
                        value.position,
                        "owned collection and String bindings must be local in this release",
                    ));
                }
                let constant = if *mutable {
                    None
                } else {
                    constants::evaluate(&value)
                };
                if *static_value {
                    let literal = constant.clone().ok_or_else(|| {
                        Diagnostic::new(
                            value.position,
                            "constexpr initializer cannot be evaluated statically",
                        )
                    })?;
                    value = Expression::literal(value.position, value.ty, literal);
                }
                let global = self.module_initializers && constant.is_none();
                let symbol = self.symbol(name);
                self.bind(
                    name,
                    Binding {
                        declared: value.ty,
                        mutable: *mutable,
                        symbol: symbol.clone(),
                        position: *name_position,
                        constant,
                        global,
                        parameter: false,
                    },
                    *name_position,
                )?;
                Lowered::Bind {
                    shared: false,
                    global,
                    symbol,
                    mutable: *mutable,
                    value,
                }
            }
            Source::Declare(name, ty) => {
                let symbol = self.symbol(name);
                self.bind(
                    name,
                    Binding {
                        declared: *ty,
                        mutable: true,
                        symbol: symbol.clone(),
                        position,
                        constant: None,
                        global: false,
                        parameter: false,
                    },
                    position,
                )?;
                Lowered::Declare { symbol, ty: *ty }
            }
            Source::AssignMember(owner, name, compound, value) => {
                self.assign_member(owner, name, *compound, value, position, guaranteed)?
            }
            Source::Assign { name, value } => {
                if self.lookup(name).is_none() && self.has_member(name) {
                    let owner = ast::Expression {
                        position,
                        kind: ast::ExpressionKind::Name("self".into()),
                    };
                    return Ok((
                        ir::Statement {
                            position,
                            kind: self
                                .assign_member(&owner, name, None, value, position, guaranteed)?,
                        },
                        false,
                    ));
                }
                let binding = self.binding(name, position)?;
                if !binding.mutable {
                    return Err(Diagnostic::new(
                        position,
                        format!("cannot assign to const binding '{name}'"),
                    ));
                }
                let value = self.expect(value, binding.declared, guaranteed)?;
                self.present_refs.remove(&binding.symbol);
                Lowered::Assign {
                    symbol: binding.symbol,
                    value,
                }
            }
            Source::AssignIndex {
                owner,
                index,
                value,
                compound,
            } => self.assign_index(owner, index, value, *compound, guaranteed)?,
            Source::Discard(value) => Lowered::Discard(self.expression(value, None, guaranteed)?),
            Source::If { arms, alternative } => {
                let mut all_return = true;
                let mut next_is_guaranteed = guaranteed;
                let mut lowered = Vec::with_capacity(arms.len());
                let outer = self.present_refs.clone();
                let mut preserved = outer.clone();
                for (source, body) in arms {
                    let condition = self.condition(source, next_is_guaranteed)?;
                    let known = constants::boolean(&condition);
                    let before_arm = self.present_refs.clone();
                    self.mark_present(source, true);
                    let (body, body_returns) =
                        self.block(body, next_is_guaranteed && known == Some(true))?;
                    preserved.retain(|name| self.present_refs.contains(name));
                    self.present_refs = before_arm;
                    self.mark_present(source, false);
                    all_return &= body_returns;
                    next_is_guaranteed &= known == Some(false);
                    lowered.push((condition, body));
                }
                let (alternative, alternative_returns) =
                    self.block(alternative, next_is_guaranteed)?;
                self.present_refs.retain(|name| preserved.contains(name));
                returns = all_return && alternative_returns;
                Lowered::If {
                    arms: lowered,
                    alternative,
                }
            }
            Source::While { condition, body } => {
                self.invalidate_loop_refs(body);
                let before_loop = self.present_refs.clone();
                let source = condition;
                let condition = self.condition(source, guaranteed)?;
                self.mark_present(source, true);
                self.loops += 1;
                let (body, _) = self.block(
                    body,
                    guaranteed && constants::boolean(&condition) == Some(true),
                )?;
                self.loops -= 1;
                self.present_refs.retain(|name| before_loop.contains(name));
                Lowered::While { condition, body }
            }
            Source::For {
                pair,
                name,
                name_position,
                declared,
                iterable,
                end,
                body,
            } => {
                self.invalidate_loop_refs(body);
                let declared = declared
                    .map(|ty| self.resolve_type(ty, position))
                    .transpose()?;
                if let Some(second) = pair {
                    let iterable = self.expression(iterable, None, guaranteed)?;
                    let Type::DictionaryItems(key, item) = iterable.ty else {
                        return Err(Diagnostic::new(
                            position,
                            "a pair loop needs dictionary.items()",
                        ));
                    };
                    if end.is_some() {
                        return Err(Diagnostic::new(position, "a pair loop cannot use .."));
                    }
                    let (key_annotation, key) = collections::iteration_type(key);
                    let (item_annotation, item) = collections::iteration_type(item);
                    require_type(*name_position, declared.unwrap(), key_annotation)?;
                    require_type(
                        second.position,
                        self.resolve_type(second.ty, second.position)?,
                        item_annotation,
                    )?;
                    self.scopes.push(HashMap::new());
                    let symbol = self.pattern_binding(name, key, *name_position)?;
                    let second = self.pattern_binding(&second.name, item, second.position)?;
                    self.loops += 1;
                    let (body, _) = self.statements(body, false)?;
                    self.loops -= 1;
                    self.end_scope();
                    return Ok((
                        ir::Statement {
                            position,
                            kind: Lowered::For {
                                symbol,
                                pair: Some(second),
                                iterable,
                                end: None,
                                body,
                            },
                        },
                        false,
                    ));
                }
                let (declared, iterable, end) = if let Some(end) = end {
                    let declared = declared.ok_or_else(|| {
                        Diagnostic::new(
                            position,
                            "expected a type annotation for a loop using '..'",
                        )
                    })?;
                    if declared.number().is_none_or(|number| number.floating()) {
                        return Err(Diagnostic::new(
                            position,
                            "range bindings require an integer type",
                        ));
                    }
                    (
                        declared,
                        self.expect(iterable, declared, guaranteed)?,
                        Some(self.expect(end, declared, guaranteed)?),
                    )
                } else {
                    let iterable = self.expression(iterable, None, guaranteed)?;
                    let element = match iterable.ty {
                        Type::Slice(item)
                        | Type::WritableSlice(item)
                        | Type::Fixed(item, _)
                        | Type::Array(item)
                        | Type::Dictionary(item, _)
                        | Type::DictionaryIter(item, _, true)
                        | Type::DictionaryIter(_, item, false) => Some(item),
                        Type::TextSplit => Some(ir::Atom::Str),
                        _ => None,
                    };
                    if let Some(item) = element {
                        let declared = declared.ok_or_else(|| {
                            Diagnostic::new(
                                position,
                                "expected a type annotation for a slice loop binding",
                            )
                        })?;
                        let (annotation, actual) = match item {
                            ir::Atom::String => (Type::Str, Type::Str),
                            ir::Atom::Variant => (Type::Variant, Type::VariantView),
                            _ => (item.ty(), item.ty()),
                        };
                        require_type(position, declared, annotation)?;
                        (actual, iterable, None)
                    } else {
                        if declared.is_some_and(|ty| ty != Type::INT) {
                            return Err(Diagnostic::new(
                                position,
                                "range() yields int, so its loop binding must be int",
                            ));
                        }
                        require_type(iterable.position, iterable.ty, Type::Range)?;
                        (Type::INT, iterable, None)
                    }
                };
                let symbol = self.symbol(name);
                self.scopes.push(HashMap::new());
                self.bind(
                    name,
                    Binding {
                        declared,
                        mutable: false,
                        symbol: symbol.clone(),
                        position: *name_position,
                        constant: None,
                        global: false,
                        parameter: false,
                    },
                    *name_position,
                )?;
                self.loops += 1;
                let (body, _) = self.statements(body, false)?;
                self.loops -= 1;
                self.end_scope();
                Lowered::For {
                    pair: None,
                    symbol,
                    iterable,
                    end,
                    body,
                }
            }
            Source::Throw(value) => {
                let value = self.expression(value, None, guaranteed)?;
                if value.ty == Type::Void || value.ty.atom().is_none() || value.ty.linear() {
                    return Err(Diagnostic::new(
                        value.position,
                        "throw requires a scalar error value",
                    ));
                }
                returns = true;
                Lowered::Throw(value)
            }
            Source::Try(body, catches) => {
                let (kind, exits) = self.try_block(body, catches, guaranteed)?;
                returns = exits;
                kind
            }
            Source::Match(value, arms) => {
                let (kind, exits) = self.match_block(value, arms, guaranteed)?;
                returns = exits;
                kind
            }
            Source::Return(value) => {
                returns = true;
                match (self.result, value) {
                    (Type::Void, None) => Lowered::Return(None),
                    (ty, Some(value)) if ty != Type::Void => {
                        let value = self.expect(value, ty, guaranteed)?;
                        if self.entry
                            && guaranteed
                            && constants::integer(&value).is_some_and(|n| !(0..=255).contains(&n))
                        {
                            return Err(Diagnostic::new(
                                value.position,
                                "main exit status must be between 0 and 255",
                            ));
                        }
                        Lowered::Return(Some(value))
                    }
                    (ty, None) if ty != Type::Void => {
                        return Err(Diagnostic::new(
                            position,
                            format!("expected a {ty} return value"),
                        ));
                    }
                    _ => {
                        return Err(Diagnostic::new(
                            position,
                            "a void entry point cannot return a value",
                        ));
                    }
                }
            }
            Source::Break | Source::Continue => {
                if self.loops == 0 {
                    return Err(Diagnostic::new(
                        position,
                        "loop control statement outside a loop",
                    ));
                }
                if matches!(statement.kind, Source::Break) {
                    Lowered::Break
                } else {
                    Lowered::Continue
                }
            }
        };
        Ok((ir::Statement { position, kind }, returns))
    }

    fn expect(
        &mut self,
        value: &ast::Expression,
        expected: Type,
        guaranteed: bool,
    ) -> Result<Expression, Diagnostic> {
        let lowered = self.expression(value, Some(expected), guaranteed)?;
        let lowered = self.reference_conversion(lowered, expected)?;
        require_type(value.position, lowered.ty, expected)?;
        Ok(lowered)
    }

    fn missing_macro(&self, name: &str, position: Position) -> Diagnostic {
        if let Some(help) = ir::Native::import_help(name) {
            return Diagnostic::new(
                position,
                format!("standard function '{name}' is not in scope"),
            )
            .with_help(help);
        }
        Diagnostic::new(
            position,
            format!("no visible macro '{name}' or supported function with that name"),
        )
        .suggest(
            name,
            crate::syntax::PRELUDE_CALLS
                .into_iter()
                .filter(|candidate| self.lookup(candidate).is_none())
                .chain(
                    self.macros
                        .values()
                        .filter(|macro_def| macro_def.body.position.line < position.line)
                        .map(|macro_def| macro_def.name.as_str()),
                ),
        )
    }

    fn expand(
        &mut self,
        name: &str,
        arguments: &[ast::Argument],
        position: Position,
        guaranteed: bool,
        context: Option<Type>,
    ) -> Result<Expression, Diagnostic> {
        if self.lookup(name).is_some() {
            return Err(Diagnostic::new(
                position,
                format!("binding '{name}' is not callable"),
            ));
        }
        let definition = self
            .macros
            .get(name)
            .copied()
            .filter(|definition| definition.body.position.line < position.line)
            .ok_or_else(|| self.missing_macro(name, position))?;
        let [argument] = arguments else {
            return Err(Diagnostic::new(
                position,
                format!("macro '{name}' takes exactly one argument"),
            ));
        };
        if argument.name.is_some() {
            return Err(Diagnostic::new(
                position,
                "macros take a positional argument",
            ));
        }
        let argument = self.expression(&argument.value, None, guaranteed)?;
        let temporary = self.symbol("macro_argument");
        let visible = self.scopes[0]
            .iter()
            .filter(|(_, binding)| binding.position.line < definition.body.position.line)
            .map(|(name, binding)| (name.clone(), binding.clone()))
            .collect();
        let parameter = Binding {
            declared: argument.ty,
            mutable: false,
            symbol: temporary.clone(),
            position: definition.body.position,
            constant: None,
            global: false,
            parameter: false,
        };
        let caller = std::mem::replace(
            &mut self.scopes,
            vec![
                visible,
                HashMap::from([(definition.parameter.clone(), parameter)]),
            ],
        );
        let result = self.expression(&definition.body, context, guaranteed);
        self.scopes = caller;
        let body = result.map_err(|error| {
            error.with_note(position, format!("in expansion of '{name}' at this call"))
        })?;
        Ok(Expression::new(
            position,
            body.ty,
            ExpressionKind::Scoped {
                temporary,
                argument: Box::new(argument),
                body: Box::new(body),
            },
        ))
    }
}

fn can_interrupt_progress(statement: &ast::Statement) -> bool {
    use ast::StatementKind::*;
    match &statement.kind {
        Return(_)
        | Throw(_)
        | Try(..)
        | Match(..)
        | Break
        | Continue
        | While { .. }
        | For { .. } => true,
        If { arms, alternative } => {
            arms.iter()
                .any(|(_, body)| body.iter().any(can_interrupt_progress))
                || alternative.iter().any(can_interrupt_progress)
        }
        _ => false,
    }
}

fn require_type(position: Position, actual: Type, expected: Type) -> Result<(), Diagnostic> {
    if actual == expected {
        Ok(())
    } else {
        Err(Diagnostic::new(
            position,
            format!("expected {expected}, found {actual}"),
        ))
    }
}

fn integer_type(position: Position, actual: Type) -> Result<ir::Number, Diagnostic> {
    actual
        .number()
        .filter(|number| !number.floating())
        .ok_or_else(|| {
            Diagnostic::new(
                position,
                format!("expected an integer type, found {actual}"),
            )
        })
}
