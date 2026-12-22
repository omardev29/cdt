mod cli_app;
mod collections;
mod expression;
mod flow;
mod functions;
mod library;
mod source_map;

use std::{
    collections::{BTreeSet, HashSet},
    fmt::Write as _,
    path::PathBuf,
};

use crate::{
    cli::Runtime,
    diagnostics::Position,
    ir::{Program, Statement, StatementKind, Type},
};
pub use source_map::SourceMap;

pub struct Emission {
    pub source: String,
    pub source_map: SourceMap,
    pub std_modules: BTreeSet<&'static str>,
    pub native_calls: BTreeSet<String>,
}

pub fn emit<'a>(
    program: &Program,
    verbose: bool,
    runtime: Runtime,
    files: impl IntoIterator<Item = (usize, PathBuf, &'a str)>,
    foreign: &crate::interop::Catalog,
    verification: bool,
) -> Emission {
    let mut emitter = Emitter {
        output: String::new(),
        fatal: false,
        verification,
        runtime,
        foreign_types: &foreign.types,
        foreign_error: foreign.native.is_some(),
        mutable_globals: program
            .globals
            .iter()
            .filter_map(|statement| match &statement.kind {
                StatementKind::Bind {
                    global: true,
                    mutable: true,
                    symbol,
                    ..
                } => Some(symbol.clone()),
                _ => None,
            })
            .collect(),
        native_calls: BTreeSet::new(),
        deferred_output: false,
        std_modules: BTreeSet::new(),
        error_types: HashSet::new(),
        handlers: Vec::new(),
        next_handler: 0,
        loops: Vec::new(),
        function_modes: program
            .functions
            .iter()
            .map(|function| (function.symbol.clone(), function.modes.clone()))
            .collect(),
        parameter_modes: std::collections::HashMap::new(),
        verbose,
        line_number: 1,
        source_map: SourceMap::default(),
    };
    emitter.source_map.set_files(files, verbose);
    if runtime.minimal() {
        emitter.line(0, "#![no_std]");
        emitter.line(0, "#![no_main]");
        emitter.line(0, "#![deny(unsafe_code)]");
    } else if foreign.native.is_some() {
        emitter.line(0, "#![deny(unsafe_code)]");
    } else {
        emitter.line(0, "#![forbid(unsafe_code)]");
    }
    emitter.line(
        0,
        "#![allow(unused_variables, unused_mut, unused_parens, unused_labels, unreachable_code)]",
    );
    emitter.line(0, "");
    if foreign.native.is_some() {
        emitter.line(
            0,
            r#"#[allow(unsafe_code, dead_code)] #[path = "native.rs"] mod cdt_native;"#,
        );
    }
    if runtime.minimal() {
        for line in [
            "extern crate alloc;",
            "extern crate self as std;",
            "extern crate self as cdelta_std;",
            "#[allow(unused_imports)] use alloc::{borrow::ToOwned, boxed::Box, string::{String, ToString}, vec, vec::Vec};",
            "pub use core::{any, convert, fmt, mem, ptr, iter, cell};",
            "pub use alloc::rc;",
            r#"#[allow(unsafe_code)] #[path = "minimal/start.rs"] mod platform;"#,
            r#"#[path = "minimal/console.rs"] mod console;"#,
            "pub use console::io;",
            "pub use platform::sync;",
        ] {
            emitter.line(0, line);
        }
    }
    let mut snapshot_classes = HashSet::new();
    if !program.classes.is_empty() {
        for stmt in program.functions.iter().flat_map(|function| &function.body) {
            if let StatementKind::Bind { value, .. } = &stmt.kind
                && let Type::Class(id) = value.ty
                && matches!(
                    value.kind,
                    crate::ir::ExpressionKind::Native(crate::ir::Native::ContractSnapshot, ..)
                )
            {
                snapshot_classes.insert(id);
            }
        }
    }
    for class in &program.classes {
        if snapshot_classes.contains(&class.id) {
            emitter.line(0, "#[derive(Clone)]");
        }
        emitter.line(
            0,
            format_args!("#[allow(dead_code)] struct CdtClass{} {{", class.id),
        );
        for (name, ty) in &class.fields {
            let ty = emitter.rust_type(*ty).replace('&', "&'static ");
            emitter.line(1, format_args!("{name}: {ty},"));
        }
        emitter.line(0, "}");
        if !class.concrete.is_empty() {
            emitter.line(
                0,
                format_args!(
                    "#[allow(dead_code)] #[derive(Clone, Copy)] enum CdtDyn{}<'a> {{",
                    class.id
                ),
            );
            for descendant in &class.concrete {
                emitter.line(1, format_args!("V{descendant}(&'a CdtClass{descendant}),"));
            }
            emitter.line(0, "}");
            emitter.line(
                0,
                format_args!("#[allow(dead_code)] impl CdtDyn{}<'_> {{", class.id),
            );
            emitter.line(1, "fn identity(self) -> (usize, *const ()) {");
            emitter.line(2, "match self {");
            for descendant in &class.concrete {
                emitter.line(3, format_args!("Self::V{descendant}(value) => ({descendant}, std::ptr::from_ref(value).cast()),"));
            }
            emitter.line(2, "}");
            emitter.line(1, "}");
            emitter.line(0, "}");
        } else {
            emitter.line(
                0,
                format_args!(
                    "type CdtDyn{}<'a> = &'a std::convert::Infallible;",
                    class.id
                ),
            );
        }
    }
    emitter.enums(program);
    emitter.functions(program);
    emitter.entry(program);
    if emitter.std_modules.contains("cli")
        && let Some(app) = &program.cli_app
    {
        emitter.cli_app(app);
    }
    emitter.errors(program);
    if emitter.foreign_error {
        emitter.line(
            0,
            "#[derive(Clone, Copy)] struct CdtForeignError(&'static str);",
        );
        emitter.line(0, "impl core::fmt::Display for CdtForeignError {");
        emitter.line(1, "fn fmt(&self, out: &mut core::fmt::Formatter<'_>) -> core::fmt::Result { out.write_str(self.0) }");
        emitter.line(0, "}");
    }
    if runtime.minimal() {
        for module in ["range", "collections", "random"] {
            if emitter.std_modules.contains(module) {
                let file = if module == "range" {
                    "range/mod.rs"
                } else if module == "collections" {
                    "dictionary.rs"
                } else {
                    "random.rs"
                };
                emitter.line(
                    0,
                    format_args!(r#"#[path = "minimal/{file}"] mod {module};"#),
                );
            }
        }
    }
    if emitter.fatal && verification {
        emitter.line(
            0,
            r#"fn cdt_fatal(message: &str) -> ! { panic!("C∆ runtime error: {message}") }"#,
        );
    } else if emitter.fatal && runtime.minimal() {
        emitter.line(0, "fn cdt_fatal(message: &str) -> ! {");
        emitter.line(1, "use std::io::Write as _;");
        emitter.line(
            1,
            r#"let _ = writeln!(std::io::stderr(), "C∆ runtime error: {message}");"#,
        );
        emitter.line(1, "platform::finish(1)");
        emitter.line(0, "}");
    } else if emitter.fatal {
        emitter.output.push_str(concat!(
            "\nfn cdt_fatal(message: &str) -> ! {\n",
            "    use std::io::Write as _;\n",
            "    let _ = writeln!(std::io::stderr().lock(), \"C∆ runtime error: {message}\");\n",
            "    std::process::exit(1)\n}\n",
        ));
    }
    Emission {
        source: emitter.output,
        source_map: emitter.source_map,
        std_modules: emitter.std_modules,
        native_calls: emitter.native_calls,
    }
}

struct Emitter<'foreign> {
    foreign_types: &'foreign [String],
    foreign_error: bool,
    mutable_globals: HashSet<String>,
    native_calls: BTreeSet<String>,
    output: String,
    fatal: bool,
    verification: bool,
    runtime: Runtime,
    deferred_output: bool,
    std_modules: BTreeSet<&'static str>,
    error_types: HashSet<Type>,
    handlers: Vec<usize>,
    next_handler: usize,
    loops: Vec<usize>,
    function_modes: std::collections::HashMap<String, Vec<crate::ir::UseMode>>,
    parameter_modes: std::collections::HashMap<String, crate::ir::UseMode>,
    verbose: bool,
    line_number: usize,
    source_map: SourceMap,
}

impl Emitter<'_> {
    fn rust_type(&mut self, ty: Type) -> String {
        let module = match ty {
            Type::Range => "range",
            Type::Thread(..) => "thread",
            Type::StdError(error) if error != crate::ir::StdError::Foreign => error.module(),
            Type::File | Type::Path => "files",
            Type::Rng => "random",
            Type::Schedule | Type::Planner => "schedule",
            Type::Watcher | Type::WatchEvent => "watchsys",
            Type::Dictionary(..) => "collections",
            _ => "",
        };
        if !module.is_empty() {
            self.std_modules.insert(module);
        }
        match ty {
            Type::Number(number) => number.rust().into(),
            Type::Bool => "bool".into(),
            Type::Str => "&str".into(),
            Type::String => "String".into(),
            Type::Range => "cdelta_std::range::Range".into(),
            Type::Thread(item, _) => format!(
                "cdelta_std::thread::Thread<Result<{}, CdtError>>",
                self.rust_type(item.ty())
            ),
            Type::Void => "()".into(),
            Type::Foreign(id) => self.foreign_types[id].clone(),
            Type::StdError(crate::ir::StdError::Foreign) => {
                self.foreign_error = true;
                "CdtForeignError".into()
            }
            Type::StdError(error) => format!("cdelta_std::{}::{}", error.module(), error.name()),
            Type::File => "cdelta_std::files::File".into(),
            Type::Path => "cdelta_std::files::PathBuf".into(),
            Type::Rng => "cdelta_std::random::Rng".into(),
            Type::Schedule => "cdelta_std::schedule::Schedule".into(),
            Type::Planner => "cdelta_std::schedule::Planner".into(),
            Type::Watcher => "cdelta_std::watchsys::Watcher".into(),
            Type::WatchEvent => "cdelta_std::watchsys::WatchEvent".into(),
            Type::TextSplit => "_".into(),
            Type::ConversionError | Type::BoundsError => "&str".into(),
            Type::Error => "CdtError".into(),
            Type::Slice(item) => format!("&[{}]", self.rust_type(item.ty())),
            Type::Array(item) => format!("Vec<{}>", self.rust_type(item.ty())),
            Type::Dictionary(key, item) => format!(
                "cdelta_std::collections::Dictionary<{}, {}>",
                self.rust_type(key.ty()),
                self.rust_type(item.ty())
            ),
            Type::DictionaryIter(..) | Type::DictionaryItems(..) => "_".into(),
            Type::Variant => "Box<dyn std::any::Any>".into(),
            Type::VariantView => "&dyn std::any::Any".into(),
            Type::Class(id) => format!("CdtClass{id}"),
            Type::ClassRef(id, dynamic, nullable) => {
                let inner = if dynamic {
                    format!("CdtDyn{id}<'_>")
                } else {
                    format!("&CdtClass{id}")
                };
                if nullable {
                    format!("Option<{inner}>")
                } else {
                    inner
                }
            }
            Type::Enum(id) => format!("CdtEnum{id}"),
            Type::Generic(_) => unreachable!("generic types are specialized before Rust emission"),
            Type::WritableSlice(item) => format!("&mut [{}]", self.rust_type(item.ty())),
            Type::Fixed(item, size) => format!("[{}; {size}]", self.rust_type(item.ty())),
            Type::SplitPair(item, writable) => {
                let slice = self.rust_type(if writable {
                    Type::WritableSlice(item)
                } else {
                    Type::Slice(item)
                });
                format!("({slice}, {slice})")
            }
            Type::SplitResult(item, writable) => format!(
                "Result<{}, &str>",
                self.rust_type(Type::SplitPair(item, writable))
            ),
            Type::Option(item) => format!("Option<{}>", self.rust_type(item.ty())),
            Type::Result(ok, err) => format!(
                "Result<{}, {}>",
                self.rust_type(ok.ty()),
                self.rust_type(err.ty())
            ),
            Type::Conversion(number) => format!("Result<{}, &'static str>", number.rust()),
        }
    }
}

impl Emitter<'_> {
    fn global_lock(&mut self, symbol: &str) -> String {
        self.fatal = true;
        format!(
            "g_{symbol}.get().unwrap_or_else(|| cdt_fatal(\"static field read before initialization\")).lock().unwrap_or_else(|_| cdt_fatal(\"static field lock is poisoned\"))"
        )
    }

    fn line(&mut self, depth: usize, code: impl std::fmt::Display) {
        for _ in 0..depth {
            self.output.push_str("    ");
        }
        writeln!(self.output, "{code}").unwrap();
        self.line_number += 1;
    }

    fn origin(&mut self, depth: usize, position: Position) {
        if self.verbose {
            let location = self.source_map.annotation(position);
            self.line(depth, format_args!("// C∆ source {location}"));
        }
        self.source_map.record(self.line_number, position);
    }

    fn block(&mut self, statements: &[Statement], depth: usize) {
        for statement in statements {
            self.statement(statement, depth);
        }
    }

    fn statement(&mut self, statement: &Statement, depth: usize) {
        self.origin(depth, statement.position);
        match &statement.kind {
            StatementKind::Bind {
                symbol,
                mutable,
                global,
                shared,
                value,
            } => {
                let ty = self.rust_type(value.ty);
                let already_shared = matches!(value.kind, crate::ir::ExpressionKind::ShareText(_));
                let value = self.expression(value);
                let qualifier = if *mutable { "mut " } else { "" };
                if *shared {
                    if self.verbose && !already_shared {
                        self.line(depth, "// Read-only String ownership shared with Rc");
                    }
                    let value = if already_shared {
                        value
                    } else {
                        format!("std::rc::Rc::new({value})")
                    };
                    self.line(
                        depth,
                        format_args!("let v_{symbol}: std::rc::Rc<String> = {value};"),
                    );
                    return;
                }
                if *global {
                    if *mutable {
                        self.line(
                            depth,
                            format_args!("let _ = g_{symbol}.set(std::sync::Mutex::new({value}));"),
                        );
                    } else {
                        self.line(depth, format_args!("let _ = g_{symbol}.set({value});"));
                    }
                    return;
                }
                self.line(
                    depth,
                    format_args!("let {qualifier}v_{symbol}: {ty} = {value};"),
                );
            }
            StatementKind::Assign { symbol, value } => {
                let value = self.expression(value);
                if self.mutable_globals.contains(symbol) {
                    let lock = self.global_lock(symbol);
                    self.line(
                        depth,
                        format_args!("{{ let cdt_value = {value}; *{lock} = cdt_value; }}"),
                    );
                    return;
                }
                let dereference =
                    if self.parameter_modes.get(symbol) == Some(&crate::ir::UseMode::Modify) {
                        "*"
                    } else {
                        ""
                    };
                self.line(depth, format_args!("{dereference}v_{symbol} = {value};"));
            }
            StatementKind::Declare { symbol, ty } => {
                let ty = self.rust_type(*ty);
                self.line(depth, format_args!("let mut v_{symbol}: {ty};"));
            }
            StatementKind::PutField(place, value) => {
                let value = self.expression(value);
                let place = self.expression(place);
                self.line(depth, format_args!("{place} = {value};"));
            }
            StatementKind::AssignIndex {
                owner,
                index,
                value,
                previous,
            } => {
                self.assignment_index(owner, index, value, previous.as_deref(), depth);
            }
            StatementKind::Discard(value) => {
                let direct_output = matches!(
                    value.kind,
                    crate::ir::ExpressionKind::Native(
                        crate::ir::Native::Print | crate::ir::Native::Println,
                        _,
                        _
                    )
                );
                if self.verification
                    && direct_output
                    && let crate::ir::ExpressionKind::Native(_, args, _) = &value.kind
                {
                    let argument = self.expression(&args[0]);
                    self.line(depth, format_args!("let _ = &({argument});"));
                    return;
                }
                self.deferred_output =
                    self.runtime.minimal() && direct_output && !self.loops.is_empty();
                let value = self.expression(value);
                self.deferred_output = false;
                self.line(depth, format_args!("let _ = {value};"));
            }
            StatementKind::If { arms, alternative } => {
                for (index, (condition, body)) in arms.iter().enumerate() {
                    if index != 0 {
                        self.origin(depth, condition.position);
                    }
                    let condition = self.expression(condition);
                    let prefix = if index == 0 { "if" } else { "else if" };
                    self.line(depth, format_args!("{prefix} {condition} {{"));
                    self.block(body, depth + 1);
                    self.line(depth, "}");
                }
                if !alternative.is_empty() {
                    self.line(depth, "else {");
                    self.block(alternative, depth + 1);
                    self.line(depth, "}");
                }
            }
            StatementKind::While { condition, body } => {
                let condition = self.expression(condition);
                let label = self.line_number;
                self.line(
                    depth,
                    format_args!("'cdt_loop_{label}: while {condition} {{"),
                );
                self.loops.push(label);
                self.block(body, depth + 1);
                self.loops.pop();
                self.line(depth, "}");
            }
            StatementKind::For {
                pair,
                symbol,
                iterable,
                end,
                body,
            } => {
                let translation = Self::collection_iterator(iterable.ty);
                let entry_types = if let Type::DictionaryItems(k, v) = iterable.ty {
                    Some((k, v))
                } else {
                    None
                };
                let slice = matches!(
                    iterable.ty,
                    Type::Slice(_) | Type::WritableSlice(_) | Type::Fixed(..)
                );
                let iterable = self.expression(iterable);
                let iterable = if let Some(end) = end {
                    let end = self.expression(end);
                    format!("({iterable})..({end})")
                } else if let Some((key, item)) = entry_types {
                    let key = Self::item_read(key, "key");
                    let item = Self::item_read(item, "value");
                    format!("({iterable}).map(|(key, value)| ({key}, {item}))")
                } else if let Some((iter, map)) = translation {
                    format!("({iterable}){iter}{map}")
                } else if slice {
                    format!("({iterable}).iter().copied()")
                } else {
                    iterable
                };
                let label = self.line_number;
                let binding = pair.as_ref().map_or_else(
                    || format!("v_{symbol}"),
                    |second| format!("(v_{symbol}, v_{second})"),
                );
                self.line(
                    depth,
                    format_args!("'cdt_loop_{label}: for {binding} in {iterable} {{"),
                );
                self.loops.push(label);
                self.block(body, depth + 1);
                self.loops.pop();
                self.line(depth, "}");
            }
            StatementKind::Throw(value) => {
                let error = self.error_variant(value.ty);
                let value = self.expression(value);
                let action = self.propagate_error(&format!("{error}({value})"));
                self.line(depth, format_args!("{action};"));
            }
            StatementKind::Try(body, catches) => self.try_block(body, catches, depth),
            StatementKind::Match(value, arms) => self.match_block(value, arms, depth),
            StatementKind::Return(Some(value)) => {
                let value = self.expression(value);
                self.line(depth, format_args!("return Ok({value});"));
            }
            StatementKind::Return(None) => self.line(depth, "return Ok(());"),
            StatementKind::Break | StatementKind::Continue => {
                let label = *self.loops.last().unwrap();
                let keyword = if matches!(statement.kind, StatementKind::Break) {
                    "break"
                } else {
                    "continue"
                };
                self.line(depth, format_args!("{keyword} 'cdt_loop_{label};"));
            }
        }
    }
}
