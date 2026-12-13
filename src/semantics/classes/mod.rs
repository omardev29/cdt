mod declarations;
mod dispatch;
mod members;
mod references;

use std::collections::BTreeMap;

use crate::{diagnostics::Position, ir::Type};

#[derive(Default)]
pub(super) struct Classes {
    pub nodes: BTreeMap<usize, ClassInfo>,
}

pub(super) struct ClassInfo {
    pub name: String,
    pub base: Option<usize>,
    pub fields: BTreeMap<String, FieldInfo>,
    pub methods: BTreeMap<String, MethodInfo>,
    pub position: Position,
    pub abstract_class: bool,
}

#[derive(Clone)]
pub(super) struct FieldInfo {
    pub slot: String,
    pub ty: Type,
    pub private: bool,
    pub stored: bool,
    pub getter: Option<String>,
    pub setter: Option<String>,
}

#[derive(Clone)]
pub(super) struct MethodInfo {
    pub symbol: String,
    pub private: bool,
    pub abstract_method: bool,
    pub parameters: Vec<Type>,
    pub result: Type,
}

impl Classes {
    pub fn ancestors(&self, id: usize) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(Some(id), |id| self.nodes[id].base)
    }

    pub fn field(&self, id: usize, name: &str) -> Option<(usize, &FieldInfo)> {
        self.ancestors(id)
            .find_map(|owner| Some((owner, self.nodes[&owner].fields.get(name)?)))
    }

    pub fn method(&self, id: usize, name: &str) -> Option<(usize, &MethodInfo)> {
        self.ancestors(id)
            .find_map(|owner| Some((owner, self.nodes[&owner].methods.get(name)?)))
    }
}

pub(super) fn specialized_symbol(symbol: &str, owner: usize, actual: usize) -> String {
    if owner == actual {
        symbol.into()
    } else {
        format!("{symbol}_on_{actual}")
    }
}
