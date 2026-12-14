use crate::{
    diagnostics::Diagnostic,
    ir::Operator,
    syntax::ast::{Import, ImportAlias, Path},
};

use super::{Kind, Parser};

impl Parser {
    pub(super) fn symbol_path(&mut self) -> Result<Path, Diagnostic> {
        let position = self.peek().position;
        let mut parts = vec![self.name()?];
        while self.take_if(&Kind::Dot) {
            parts.push(self.name()?);
        }
        Ok(Path { parts, position })
    }

    pub(super) fn qualified_tail(&mut self, name: &mut String) -> Result<(), Diagnostic> {
        while self.take_if(&Kind::Dot) {
            name.push('.');
            name.push_str(&self.name()?);
        }
        Ok(())
    }

    pub(super) fn import(&mut self) -> Result<Import, Diagnostic> {
        let position = self.peek().position;
        let mut parts = vec![self.name()?];
        let mut namespace_star = false;
        while self.take_if(&Kind::Dot) {
            if self.take_if(&Kind::Operator(Operator::Multiply)) {
                namespace_star = true;
                break;
            }
            parts.push(self.name()?);
        }
        let path = Path { parts, position };
        let alias = if namespace_star {
            ImportAlias::NamespaceStar
        } else if self.take_if(&Kind::As) {
            if self.take_if(&Kind::Operator(Operator::Multiply)) {
                ImportAlias::Star
            } else {
                ImportAlias::Name(self.name()?)
            }
        } else {
            ImportAlias::Default
        };
        match &alias {
            ImportAlias::Name(name) => {
                self.imported_names.insert(name.clone());
            }
            ImportAlias::Default | ImportAlias::NamespaceStar => {
                self.imported_names
                    .insert(path.parts.last().unwrap().clone());
            }
            ImportAlias::Star => {
                self.imported_names.insert("*".into());
            }
        }
        self.expect(Kind::Newline, "expected a newline after import")?;
        Ok(Import { path, alias })
    }
}
