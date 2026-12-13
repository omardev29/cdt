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
        let path = self.symbol_path()?;
        let alias = if self.take_if(&Kind::As) {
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
            ImportAlias::Default => {
                self.imported_names.insert(path.parts[0].clone());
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
