use std::fmt::Write as _;

use crate::ir::{Atom, CollectionOp as Op, Expression, Type};

use super::Emitter;

impl Emitter<'_> {
    pub(super) fn dictionary(&mut self, pairs: &[(Expression, Expression)]) -> String {
        self.std_modules.insert("collections");
        let mut code =
            "{ let mut cdt_dict = cdelta_std::collections::Dictionary::new(); ".to_owned();
        for (key, value) in pairs {
            let key = self.expression(key);
            let value = self.expression(value);
            write!(code, "let _ = cdt_dict.insert({key}, {value}); ").unwrap();
        }
        code.push_str("cdt_dict }");
        code
    }

    pub(super) fn collection_key(&mut self, key: &Expression) -> String {
        let value = self.expression(key);
        match key.ty {
            Type::Str => value,
            Type::String => format!("({value}).as_str()"),
            _ => format!("&({value})"),
        }
    }

    pub(super) fn collection_index(
        &mut self,
        owner: &Expression,
        index: &Expression,
        item: Type,
    ) -> String {
        self.fatal = true;
        let lookup = if matches!(owner.ty, Type::Dictionary(..)) {
            let key = self.collection_key(index);
            format!(
                "({}).get({key}).unwrap_or_else(|| cdt_fatal(\"dictionary key does not exist\"))",
                self.expression(owner)
            )
        } else {
            let index = self.expression(index);
            format!(
                "({}).get(usize::try_from({index}).unwrap_or(usize::MAX)).unwrap_or_else(|| cdt_fatal(\"array or slice index is out of bounds\"))",
                self.expression(owner)
            )
        };
        match item {
            Type::Str
                if matches!(
                    owner.ty,
                    Type::Array(Atom::String) | Type::Dictionary(_, Atom::String)
                ) =>
            {
                format!("({lookup}).as_str()")
            }
            Type::WatchEvent | Type::Array(_) => format!("({lookup}).clone()"),
            Type::VariantView => format!("({lookup}).as_ref()"),
            _ => format!("*({lookup})"),
        }
    }

    pub(super) fn collection(&mut self, owner: &Expression, op: Op, args: &[Expression]) -> String {
        let dictionary = matches!(owner.ty, Type::Dictionary(..));
        let get_copy = if matches!(
            owner.ty,
            Type::Array(Atom::WatchEvent)
                | Type::Slice(Atom::WatchEvent)
                | Type::WritableSlice(Atom::WatchEvent)
                | Type::Dictionary(_, Atom::WatchEvent)
        ) {
            "cloned"
        } else {
            "copied"
        };
        let owner = self.expression(owner);
        let argument = |this: &mut Self, index| this.expression(&args[index]);
        match op {
            Op::Get if dictionary => {
                format!(
                    "({owner}).get({}).{get_copy}()",
                    self.collection_key(&args[0])
                )
            }
            Op::Get => format!(
                "({owner}).get(usize::try_from({}).unwrap_or(usize::MAX)).{get_copy}()",
                argument(self, 0)
            ),
            Op::Push => format!("({owner}).push({})", argument(self, 0)),
            Op::Pop => format!("({owner}).pop()"),
            Op::Reserve => {
                self.fatal = true;
                format!(
                    "{{ let cdt_capacity = usize::try_from({}).unwrap_or_else(|_| cdt_fatal(\"invalid array capacity\")); let cdt_array = &mut ({owner}); cdt_array.try_reserve(cdt_capacity).unwrap_or_else(|_| cdt_fatal(\"cannot reserve array capacity\")); }}",
                    argument(self, 0)
                )
            }
            Op::Insert => format!(
                "({owner}).insert({}, {})",
                argument(self, 0),
                argument(self, 1)
            ),
            Op::Remove => format!("({owner}).remove({})", self.collection_key(&args[0])),
            Op::Keys => format!("({owner}).keys()"),
            Op::Values => format!("({owner}).values()"),
            Op::Items => format!("({owner}).items()"),
        }
    }

    pub(super) fn collection_iterator(ty: Type) -> Option<(&'static str, &'static str)> {
        let (item, iterator) = match ty {
            Type::Dictionary(key, _) => (key, ".keys()"),
            Type::DictionaryIter(key, _, true) => (key, ""),
            Type::DictionaryIter(_, item, false) => (item, ""),
            Type::Array(item)
            | Type::Fixed(item, _)
            | Type::Slice(item)
            | Type::WritableSlice(item) => (item, ".iter()"),
            _ => return None,
        };
        let map = match item {
            Atom::String => ".map(String::as_str)",
            Atom::Variant => ".map(Box::as_ref)",
            Atom::WatchEvent => ".cloned()",
            _ => ".copied()",
        };
        Some((iterator, map))
    }
}

impl Emitter<'_> {
    pub(super) fn variant_match(
        &mut self,
        value: &Expression,
        arms: &[crate::ir::MatchArm],
        depth: usize,
    ) {
        use crate::ir::Pattern;
        let label = self.line_number;
        let borrow = if value.ty == Type::Variant && !crate::ir::match_moves(value.ty, arms) {
            "&"
        } else {
            ""
        };
        let value = self.expression(value);
        self.line(depth, format_args!("'cdt_variant_{label}: {{"));
        self.line(
            depth + 1,
            format_args!("let cdt_subject = {borrow}({value});"),
        );
        for arm in arms {
            match &arm.pattern {
                Pattern::Variant(ty, name) if ty.linear() => {
                    let ty = self.rust_type(*ty).replace('&', "&'static ");
                    self.line(depth + 1, format_args!("if cdt_subject.is::<{ty}>() {{"));
                    self.line(depth + 2, format_args!("let v_{name} = *cdt_subject.downcast::<{ty}>().unwrap_or_else(|_| unreachable!());"));
                    self.block(&arm.body, depth + 2);
                    self.line(depth + 2, format_args!("break 'cdt_variant_{label};"));
                    self.line(depth + 1, "}");
                }
                Pattern::Variant(ty, name) => {
                    let ty = self.rust_type(*ty).replace('&', "&'static ");
                    self.line(
                        depth + 1,
                        format_args!(
                            "if let Some(&v_{name}) = cdt_subject.downcast_ref::<{ty}>() {{"
                        ),
                    );
                    self.variant_arm(arm, depth + 2, label);
                    self.line(depth + 1, "}");
                }
                Pattern::Binding(name) => {
                    self.line(depth + 1, "{");
                    self.line(depth + 2, format_args!("let v_{name} = cdt_subject;"));
                    self.variant_arm(arm, depth + 2, label);
                    self.line(depth + 1, "}");
                }
                Pattern::Wildcard => self.variant_arm(arm, depth + 1, label),
                _ => unreachable!("checked Variant pattern"),
            }
        }
        self.line(
            depth + 1,
            "unreachable!(\"checked exhaustive Variant match\");",
        );
        self.line(depth, "}");
    }

    fn variant_arm(&mut self, arm: &crate::ir::MatchArm, depth: usize, label: usize) {
        if let Some(guard) = &arm.guard {
            let guard = self.expression(guard);
            self.line(depth, format_args!("if {guard} {{"));
            self.block(&arm.body, depth + 1);
            self.line(depth + 1, format_args!("break 'cdt_variant_{label};"));
            self.line(depth, "}");
        } else {
            self.block(&arm.body, depth);
            self.line(depth, format_args!("break 'cdt_variant_{label};"));
        }
    }
}

impl Emitter<'_> {
    pub(super) fn enums(&mut self, program: &crate::ir::Program) {
        for enumeration in &program.enums {
            let hashable = enumeration
                .variants
                .iter()
                .flatten()
                .all(|ty| ty.number().is_none_or(|number| !number.floating()));
            let id = enumeration.id;
            let derivations = if hashable {
                "Debug, Clone, Copy, PartialEq, Eq, Hash"
            } else {
                "Debug, Clone, Copy, PartialEq"
            };
            self.line(0, format_args!("#[derive({derivations})]"));
            self.line(0, format_args!("enum CdtEnum{id} {{"));
            for (variant, fields) in enumeration.variants.iter().enumerate() {
                let fields = fields
                    .iter()
                    .map(|ty| self.rust_type(*ty).replace('&', "&'static "))
                    .collect::<Vec<_>>()
                    .join(", ");
                self.line(1, format_args!("V{variant}({fields}),"));
            }
            self.line(0, "}");
            self.line(0, format_args!("impl std::fmt::Display for CdtEnum{id} {{"));
            self.line(
                1,
                "fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {",
            );
            self.line(2, "std::fmt::Debug::fmt(self, out)");
            self.line(1, "}");
            self.line(0, "}");
        }
    }
}

impl Emitter<'_> {
    pub(super) fn assignment_index(
        &mut self,
        owner: &Expression,
        index: &Expression,
        value: &Expression,
        previous: Option<&str>,
        depth: usize,
    ) {
        let dictionary = matches!(owner.ty, Type::Dictionary(..));
        let owner = self.expression(owner);
        if dictionary && previous.is_none() {
            let index = self.expression(index);
            let value = self.expression(value);
            self.line(
                depth,
                format_args!("let _ = ({owner}).insert({index}, {value});"),
            );
            return;
        }
        self.fatal = true;
        self.line(depth, "{");
        if dictionary {
            if index.ty == Type::String {
                let key = self.expression(index);
                self.line(depth + 1, format_args!("let cdt_owned_key = &({key});"));
                self.line(depth + 1, "let cdt_key = cdt_owned_key.as_str();");
            } else {
                let key = self.collection_key(index);
                self.line(depth + 1, format_args!("let cdt_key = {key};"));
            }
            let previous = previous.unwrap();
            self.line(depth + 1, format_args!("let v_{previous} = *({owner}).get(cdt_key).unwrap_or_else(|| cdt_fatal(\"dictionary key does not exist\"));"));
            let value = self.expression(value);
            self.line(depth + 1, format_args!("let cdt_value = {value};"));
            self.line(depth + 1, format_args!("*({owner}).get_mut(cdt_key).unwrap_or_else(|| cdt_fatal(\"dictionary key does not exist\")) = cdt_value;"));
        } else {
            let index = self.expression(index);
            self.line(
                depth + 1,
                format_args!("let cdt_index = usize::try_from({index}).unwrap_or(usize::MAX);"),
            );
            self.line(depth + 1, format_args!("if cdt_index >= ({owner}).len() {{ cdt_fatal(\"array or slice index is out of bounds\"); }}"));
            if let Some(previous) = previous {
                self.line(
                    depth + 1,
                    format_args!("let v_{previous} = ({owner})[cdt_index];"),
                );
            }
            let value = self.expression(value);
            self.line(depth + 1, format_args!("let cdt_value = {value};"));
            self.line(depth + 1, format_args!("({owner})[cdt_index] = cdt_value;"));
        }
        self.line(depth, "}");
    }
}

impl Emitter<'_> {
    pub(super) fn item_read(item: Atom, name: &str) -> String {
        match item {
            Atom::String => format!("{name}.as_str()"),
            Atom::Variant => format!("{name}.as_ref()"),
            _ => format!("*{name}"),
        }
    }
}
