mod static_classes;
pub(crate) mod tree;
mod types;

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::{
    diagnostics::{Diagnostic, Position},
    syntax::ast::{self, ImportAlias, StatementKind},
};

use super::Module;

type Names = BTreeMap<String, String>;

#[derive(Default)]
struct Surface {
    internal: Names,
    public: Names,
}

pub(super) fn combine(mut modules: Vec<Module>) -> Result<ast::Program, Diagnostic> {
    for module in &mut modules {
        static_classes::extract(&mut module.program)?;
    }
    let mut surfaces = build_surfaces(&mut modules)?;
    let mut visited = HashSet::new();
    for index in 0..modules.len() {
        publish(
            index,
            &modules,
            &mut surfaces,
            &mut visited,
            &mut HashSet::new(),
        )?;
    }
    let class_ids: HashMap<_, _> = modules
        .iter()
        .enumerate()
        .flat_map(|(index, module)| {
            module
                .program
                .classes
                .iter()
                .filter(|class| !class.static_class)
                .map(move |class| (canonical(index, &class.name), class.id))
        })
        .collect();
    for (index, module) in modules.iter_mut().enumerate() {
        let symbols = imported(index, module, &surfaces)?;
        rewrite(index, module, symbols, &class_ids)?;
    }
    let mut combined = modules.remove(0).program;
    let entry_globals = std::mem::take(&mut combined.globals);
    for module in modules.into_iter().rev() {
        combined.globals.extend(module.program.globals);
        combined.functions.extend(module.program.functions);
        combined.enums.extend(module.program.enums);
        combined.classes.extend(module.program.classes);
        combined.macros.extend(module.program.macros);
    }
    combined.globals.extend(entry_globals);
    combined.classes.retain(|class| !class.static_class);
    combined.globals = order_initializers(combined.globals, &combined.functions, &combined.macros)?;
    Ok(combined)
}

fn canonical(module: usize, name: &str) -> String {
    if module == 0 {
        name.into()
    } else {
        format!("cdt_mod_{module}_{name}")
    }
}

fn build_surfaces(modules: &mut [Module]) -> Result<Vec<Surface>, Diagnostic> {
    let mut surfaces = Vec::new();
    for (index, module) in modules.iter_mut().enumerate() {
        let mut surface = Surface::default();
        for class in &module.program.classes {
            let mut exposed = vec![class.name.clone()];
            if !class.static_class {
                exposed.push(format!("{}.new", class.name));
            }
            for name in exposed {
                insert(
                    &mut surface.internal,
                    name.clone(),
                    canonical(index, &name),
                    class.position,
                )?;
                if class.exported {
                    insert(
                        &mut surface.public,
                        name.clone(),
                        canonical(index, &name),
                        class.position,
                    )?;
                }
            }
        }
        for enumeration in &module.program.enums {
            for (variant, (name, _)) in enumeration.variants.iter().enumerate() {
                let qualified = format!("{}.{name}", enumeration.name);
                let symbol = enumeration.constructor(variant);
                surface.internal.insert(qualified.clone(), symbol.clone());
                if enumeration.exported {
                    surface.public.insert(qualified, symbol);
                }
            }
        }
        for statement in &module.program.globals {
            if let StatementKind::Bind { name, .. } = &statement.kind {
                if !module.program.private_static.contains(name) {
                    surface
                        .internal
                        .insert(name.clone(), canonical(index, name));
                }
                if module.program.exported_values.contains(name) {
                    surface.public.insert(name.clone(), canonical(index, name));
                }
            }
        }
        let mut overloads = HashMap::<_, (bool, bool)>::new();
        for function in &module.program.functions {
            let group = overloads.entry(function.name.clone()).or_default();
            if function.exported {
                group.0 = true;
            } else {
                group.1 = true;
            }
        }
        for function in &mut module.program.functions {
            let name = &function.name;
            if module.program.globals.iter().any(|statement| matches!(&statement.kind, StatementKind::Bind { name: field, .. } if field == name)) {
                return Err(Diagnostic::new(function.position, format!("function '{name}' conflicts with a module value")));
            }
            if !module.program.private_static.contains(name) {
                surface
                    .internal
                    .insert(name.clone(), canonical(index, name));
            }
            if function.exported {
                let exposure = if overloads[name].1 {
                    format!("cdt_api_{index}_{name}")
                } else {
                    canonical(index, name)
                };
                if exposure != canonical(index, name) {
                    function.aliases.push(exposure.clone());
                }
                surface.public.insert(name.clone(), exposure);
            }
        }
        surfaces.push(surface);
    }
    Ok(surfaces)
}

fn publish(
    index: usize,
    modules: &[Module],
    surfaces: &mut [Surface],
    visited: &mut HashSet<usize>,
    active: &mut HashSet<usize>,
) -> Result<(), Diagnostic> {
    if visited.contains(&index) || !active.insert(index) {
        return Ok(());
    }
    let module = &modules[index];
    for import in &module.imports {
        if let super::ImportTarget::Source { module, .. } = import.target {
            publish(module, modules, surfaces, visited, active)?;
        }
    }
    if module.program.using.iter().any(|(exported, _)| *exported) {
        let mut symbols = imported(index, module, surfaces)?;
        for (exported, path) in &module.program.using {
            let (alias, value) = using(&mut symbols, path)?;
            if *exported && let Some(constructor) = symbols.get(&format!("{alias}.new")) {
                insert(
                    &mut surfaces[index].public,
                    format!("{alias}.new"),
                    constructor.clone(),
                    path.position,
                )?;
            }
            if *exported
                && surfaces[index]
                    .public
                    .insert(alias.clone(), value)
                    .is_some()
            {
                return Err(Diagnostic::new(
                    path.position,
                    format!("duplicate export '{alias}'"),
                ));
            }
        }
    }
    active.remove(&index);
    visited.insert(index);
    Ok(())
}

fn imported(index: usize, module: &Module, surfaces: &[Surface]) -> Result<Names, Diagnostic> {
    let mut names = surfaces[index].internal.clone();
    for (source, resolved) in module.program.imports.iter().zip(&module.imports) {
        if let super::ImportTarget::Foreign(items) = &resolved.target {
            for (suffix, symbol) in items {
                let alias = match &source.alias {
                    ImportAlias::Name(name) => format_alias(name, suffix),
                    ImportAlias::Default | ImportAlias::NamespaceStar => {
                        format_alias(source.path.parts.last().unwrap(), suffix)
                    }
                    ImportAlias::Star => {
                        return Err(Diagnostic::new(
                            source.path.position,
                            "foreign imports retain their namespace; use a dotted wildcard or an explicit alias",
                        ));
                    }
                };
                insert(&mut names, alias, symbol.clone(), source.path.position)?;
            }
            continue;
        }
        let super::ImportTarget::Source {
            package,
            module: other_index,
        } = resolved.target
        else {
            import_standard(source, &mut names)?;
            continue;
        };
        let fallback = source.path.parts.last().unwrap();
        let other = &surfaces[other_index];
        let public_only = matches!(source.alias, ImportAlias::Star)
            || other_index != index && module.package != package;
        let visible = if public_only {
            &other.public
        } else {
            &other.internal
        };
        if let Some(member) = &resolved.member {
            let symbol = visible
                .get(member)
                .or_else(|| {
                    if public_only {
                        None
                    } else {
                        other.public.get(member)
                    }
                })
                .ok_or_else(|| {
                    Diagnostic::new(
                        source.path.position,
                        format!("member '{member}' is not visible in this module"),
                    )
                })?;
            let alias = match &source.alias {
                ImportAlias::Star | ImportAlias::NamespaceStar => {
                    return Err(Diagnostic::new(
                        source.path.position,
                        "star imports require a module",
                    ));
                }
                ImportAlias::Name(name) => name,
                ImportAlias::Default => fallback,
            };
            insert(
                &mut names,
                alias.clone(),
                symbol.clone(),
                source.path.position,
            )?;
            let prefix = format!("{member}.");
            for (name, value) in visible.iter().filter(|(name, _)| name.starts_with(&prefix)) {
                insert(
                    &mut names,
                    format!("{alias}.{}", &name[prefix.len()..]),
                    value.clone(),
                    source.path.position,
                )?;
            }
        } else {
            let alias = match &source.alias {
                ImportAlias::Star => None,
                ImportAlias::Name(name) => Some(name.clone()),
                ImportAlias::Default | ImportAlias::NamespaceStar => Some(fallback.clone()),
            };
            let mut selected = visible.clone();
            if !public_only {
                selected.extend(
                    other
                        .public
                        .iter()
                        .filter(|(name, _)| !visible.contains_key(*name))
                        .map(|(name, value)| (name.clone(), value.clone())),
                );
            }
            for (name, symbol) in selected {
                let name = alias
                    .as_ref()
                    .map_or_else(|| name.clone(), |alias| format!("{alias}.{name}"));
                insert(&mut names, name, symbol, source.path.position)?;
            }
        }
    }
    Ok(names)
}

fn import_standard(source: &ast::Import, names: &mut Names) -> Result<(), Diagnostic> {
    let path = source.path.parts.join(".");
    let prefix = format!("{path}.");
    let module = source.path.parts.len() <= 2;
    let mut matched = false;
    for (group, member) in crate::ir::Native::ALL.iter().map(|op| op.names()) {
        if group.is_empty() {
            continue;
        }
        let symbol = format!("std.{group}.{member}");
        let suffix = if symbol == path {
            ""
        } else if let Some(tail) = symbol.strip_prefix(&prefix) {
            tail
        } else {
            continue;
        };
        matched = true;
        let alias = match &source.alias {
            ImportAlias::Star => {
                return Err(Diagnostic::new(
                    source.path.position,
                    "standard library modules retain their namespace; use a dotted wildcard or an explicit alias",
                ));
            }
            ImportAlias::NamespaceStar if !module => {
                return Err(Diagnostic::new(
                    source.path.position,
                    "star imports require a module",
                ));
            }
            ImportAlias::Name(alias) => format_alias(alias, suffix),
            ImportAlias::Default | ImportAlias::NamespaceStar => {
                format_alias(source.path.parts.last().unwrap(), suffix)
            }
        };
        insert(names, alias, format!("#{symbol}"), source.path.position)?;
    }
    if matched {
        Ok(())
    } else {
        Err(Diagnostic::new(
            source.path.position,
            format!("unknown standard library import '{path}'"),
        ))
    }
}

fn format_alias(alias: &str, suffix: &str) -> String {
    if suffix.is_empty() {
        alias.to_owned()
    } else {
        format!("{alias}.{suffix}")
    }
}

fn insert(
    names: &mut Names,
    name: String,
    symbol: String,
    position: Position,
) -> Result<(), Diagnostic> {
    if names.insert(name.clone(), symbol).is_some() {
        return Err(Diagnostic::new(
            position,
            format!("import or using alias '{name}' conflicts with a visible symbol"),
        ));
    }
    Ok(())
}

fn using(names: &mut Names, path: &ast::Path) -> Result<(String, String), Diagnostic> {
    let qualified = path.parts.join(".");
    if path.parts.len() < 2 {
        return Err(Diagnostic::new(
            path.position,
            "using requires a visible qualified symbol",
        ));
    }
    let value = names.get(&qualified).cloned().ok_or_else(|| {
        Diagnostic::new(path.position, format!("cannot resolve using '{qualified}'"))
    })?;
    let name = path.parts.last().unwrap().clone();
    insert(names, name.clone(), value.clone(), path.position)?;
    let prefix = format!("{qualified}.");
    let members: Vec<_> = names
        .iter()
        .filter_map(|(key, value)| {
            key.strip_prefix(&prefix)
                .map(|member| (format!("{name}.{member}"), value.clone()))
        })
        .collect();
    for (alias, value) in members {
        insert(names, alias, value, path.position)?;
    }
    Ok((name, value))
}

fn rewrite(
    index: usize,
    module: &mut Module,
    imports: Names,
    class_ids: &HashMap<String, usize>,
) -> Result<(), Diagnostic> {
    let mut names = imports;
    for definition in &module.program.macros {
        insert(
            &mut names,
            definition.name.clone(),
            canonical(index, &definition.name),
            definition.body.position,
        )?;
    }
    let private = module.program.private_static.clone();
    let with_using = |position: Position, owner: Option<&str>| {
        let mut scoped = names.clone();
        for (_, path) in &module.program.using {
            if path.position.line <= position.line {
                using(&mut scoped, path)?;
            }
        }
        if let Some(owner) = owner {
            let prefix = format!("{owner}.");
            for member in private.iter().filter(|name| name.starts_with(&prefix)) {
                scoped.insert(member.clone(), canonical(index, member));
            }
        }
        Ok::<_, Diagnostic>(scoped)
    };
    for definition in &mut module.program.macros {
        let symbols = with_using(definition.body.position, None)?;
        tree::rewrite_expression(
            &mut definition.body,
            &symbols,
            &HashSet::from([definition.parameter.clone()]),
        )?;
        definition.name = canonical(index, &definition.name);
    }
    for statement in &mut module.program.globals {
        if let StatementKind::Bind { name, value, .. } = &mut statement.kind {
            let symbols = with_using(
                statement.position,
                name.rsplit_once('.').map(|(owner, _)| owner),
            )?;
            tree::rewrite_expression(value, &symbols, &HashSet::new())?;
            *name = canonical(index, name);
        }
    }
    for function in &mut module.program.functions {
        let symbols = with_using(
            function.position,
            function.name.rsplit_once('.').map(|(owner, _)| owner),
        )?;
        for parameter in &mut function.parameters {
            if let Some(default) = &mut parameter.default {
                tree::rewrite_expression(default, &symbols, &HashSet::new())?;
            }
        }
        let locals = function.parameters.iter().map(|p| p.name.clone()).collect();
        tree::rewrite_block(&mut function.body, &symbols, locals)?;
        function.name = canonical(index, &function.name);
    }
    for class in &mut module.program.classes {
        let symbols = with_using(class.position, Some(&class.name))?;
        if let Some(base) = &mut class.base
            && let Some(symbol) = symbols.get(base)
        {
            *base = symbol.clone();
        }
        let mut locals = HashSet::from(["self".to_owned(), "super".to_owned()]);
        locals.extend(class.fields.iter().map(|field| field.name.clone()));
        locals.extend(
            class
                .methods
                .iter()
                .map(|method| method.function.name.clone()),
        );
        let rewrite_method = |function: &mut ast::Function| -> Result<(), Diagnostic> {
            for parameter in &mut function.parameters {
                if let Some(default) = &mut parameter.default {
                    tree::rewrite_expression(default, &symbols, &HashSet::new())?;
                }
            }
            let mut method_locals = locals.clone();
            method_locals.extend(function.parameters.iter().map(|param| param.name.clone()));
            tree::rewrite_block(&mut function.body, &symbols, method_locals)
        };
        for method in &mut class.methods {
            rewrite_method(&mut method.function)?;
        }
        for field in &mut class.fields {
            if let Some(initial) = &mut field.initial {
                tree::rewrite_expression(initial, &symbols, &locals)?;
            }
            for accessor in [&mut field.getter, &mut field.setter].into_iter().flatten() {
                if let ast::Accessor::Inline(function) = accessor {
                    rewrite_method(function)?;
                }
            }
        }
        class.name = canonical(index, &class.name);
    }
    let symbols = with_using(module.program.position, None)?;
    tree::rewrite_block(&mut module.program.body, &symbols, HashSet::new())?;
    let mut ids = HashMap::new();
    for (path, pending) in &module.program.class_types {
        let name = path.parts.join(".");
        let symbols = with_using(path.position, None)?;
        let id = symbols
            .get(&name)
            .and_then(|resolved| class_ids.get(resolved))
            .ok_or_else(|| {
                Diagnostic::new(path.position, format!("unknown class type '{name}'"))
            })?;
        ids.insert(*pending, *id);
    }
    types::program(&mut module.program, &ids);
    Ok(())
}

fn order_initializers(
    globals: Vec<ast::Statement>,
    functions: &[ast::Function],
    macros: &[ast::Macro],
) -> Result<Vec<ast::Statement>, Diagnostic> {
    let mut indices = HashMap::new();
    for (index, declaration) in globals.iter().enumerate() {
        if let StatementKind::Bind { name, .. } = &declaration.kind {
            indices.insert(name.as_str(), index);
        }
    }
    let mut order = Vec::new();
    let mut active = Vec::new();
    let mut complete = HashSet::new();
    for index in 0..globals.len() {
        visit_initializer(
            index,
            &globals,
            &indices,
            functions,
            macros,
            &mut Schedule {
                order: &mut order,
                active: &mut active,
                complete: &mut complete,
            },
        )?;
    }
    let mut values: Vec<_> = globals.into_iter().map(Some).collect();
    Ok(order
        .into_iter()
        .map(|index| values[index].take().unwrap())
        .collect())
}

struct Schedule<'a> {
    order: &'a mut Vec<usize>,
    active: &'a mut Vec<usize>,
    complete: &'a mut HashSet<usize>,
}

fn visit_initializer(
    index: usize,
    globals: &[ast::Statement],
    indices: &HashMap<&str, usize>,
    functions: &[ast::Function],
    macros: &[ast::Macro],
    schedule: &mut Schedule<'_>,
) -> Result<(), Diagnostic> {
    let declaration = &globals[index];
    if schedule.complete.contains(&index) {
        return Ok(());
    }
    if let Some(start) = schedule.active.iter().position(|active| *active == index) {
        let cycle = schedule.active[start..]
            .iter()
            .chain(std::iter::once(&index))
            .map(|i| {
                let StatementKind::Bind { name, .. } = &globals[*i].kind else {
                    unreachable!()
                };
                name.as_str()
            })
            .collect::<Vec<_>>()
            .join(" -> ");
        return Err(Diagnostic::new(
            declaration.position,
            format!("value initialization cycle: {cycle}"),
        ));
    }
    let StatementKind::Bind { value, .. } = &declaration.kind else {
        unreachable!()
    };
    schedule.active.push(index);
    let mut names = tree::dependencies(value, functions, macros);
    names.sort();
    names.dedup();
    for name in names {
        if let Some(&next) = indices.get(name.as_str()) {
            visit_initializer(next, globals, indices, functions, macros, schedule)?;
        }
    }
    schedule.active.pop();
    schedule.complete.insert(index);
    schedule.order.push(index);
    Ok(())
}
