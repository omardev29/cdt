use crate::{
    diagnostics::{Diagnostic, Position},
    ir::Type,
    syntax::ast::{Accessor, Class, Field, Function, Method, Parameter},
};

use super::{Kind, Parser};

impl Parser {
    pub(super) fn class(&mut self, exported: bool) -> Result<Class, Diagnostic> {
        let static_class = self.take_if(&Kind::Static);
        let abstract_class = self.take_if(&Kind::Abstract);
        let position = self.peek().position;
        self.expect(Kind::Class, "expected 'class'")?;
        let name = self.name()?;
        let base = if self.take_if(&Kind::Extends) {
            Some(self.symbol_path()?.parts.join("."))
        } else {
            None
        };
        if static_class && (abstract_class || base.is_some()) {
            return Err(Diagnostic::new(
                position,
                "a static class cannot be abstract or extend another class",
            ));
        }
        self.expect(Kind::Colon, "expected ':' after class declaration")?;
        self.expect(Kind::Newline, "expected a newline before class members")?;
        self.expect(Kind::Indent, "expected tab-indented class members")?;
        let mut fields = Vec::new();
        let mut methods = Vec::new();
        let mut private = false;
        while !self.take_if(&Kind::Dedent) {
            let at = self.peek().position;
            if matches!(self.peek().kind, Kind::Private | Kind::Public) {
                private = self.tokens.next().unwrap().kind == Kind::Private;
                self.expect(Kind::Colon, "expected ':' after access label")?;
                self.expect(Kind::Newline, "expected a newline after access label")?;
                if !matches!(
                    self.peek().kind,
                    Kind::Var | Kind::Func | Kind::Override | Kind::Abstract | Kind::Static
                ) {
                    return Err(Diagnostic::new(
                        at,
                        "an access label needs a following member at the same indentation",
                    ));
                }
            } else if self.take_if(&Kind::Var) {
                fields.push(self.field(private, at)?);
            } else {
                let static_method = self.take_if(&Kind::Static) || static_class;
                let abstract_method = self.take_if(&Kind::Abstract);
                let overrides = self.take_if(&Kind::Override);
                if self.peek().kind != Kind::Func {
                    return Err(Diagnostic::new(
                        at,
                        "expected a class field, method, or access label",
                    ));
                }
                if static_method && (abstract_method || overrides) {
                    return Err(Diagnostic::new(
                        at,
                        "a static method cannot be abstract or override an instance method",
                    ));
                }
                methods.push(Method {
                    static_method,
                    function: self.function(false, abstract_method)?,
                    private,
                    abstract_method,
                    overrides,
                });
            }
        }
        Ok(Class {
            id: position.line,
            name,
            position,
            exported,
            abstract_class,
            static_class,
            base,
            fields,
            methods,
        })
    }

    fn field(&mut self, private: bool, position: Position) -> Result<Field, Diagnostic> {
        let name = self.name()?;
        self.expect(Kind::Colon, "expected a field type annotation")?;
        let ty = self.type_name()?;
        let initial = self
            .take_if(&Kind::Assign)
            .then(|| self.expression(0))
            .transpose()?;
        let mut field = Field {
            name,
            position,
            ty,
            private,
            initial,
            getter: None,
            setter: None,
        };
        if !self.take_if(&Kind::Colon) {
            self.expect(Kind::Newline, "expected a newline or property accessors")?;
            return Ok(field);
        }
        let indented = self.take_if(&Kind::Newline);
        if indented {
            self.expect(Kind::Indent, "expected tab-indented property accessors")?;
        }
        loop {
            let position = self.peek().position;
            let name = self.name()?;
            let getter = match name.as_str() {
                "get" => true,
                "set" => false,
                _ => return Err(Diagnostic::new(position, "expected a get or set accessor")),
            };
            let accessor = if self.take_if(&Kind::Assign) {
                let linked = Accessor::Linked(self.name()?);
                if !self.take_if(&Kind::Comma) {
                    self.expect(Kind::Newline, "expected a newline after linked accessor")?;
                }
                linked
            } else {
                if !indented {
                    return Err(Diagnostic::new(
                        position,
                        "an inline accessor needs an indented block",
                    ));
                }
                let mut parameters = Vec::new();
                if !getter {
                    self.expect(Kind::LeftParen, "expected a setter parameter")?;
                    let param = self.name()?;
                    self.expect(Kind::RightParen, "expected ')' after the setter parameter")?;
                    parameters.push(Parameter {
                        name: param,
                        position,
                        ty,
                        default: None,
                        variadic: false,
                    });
                }
                Accessor::Inline(Function {
                    contracts: Vec::new(),
                    asynchronous: false,
                    exported: false,
                    member: None,
                    aliases: Vec::new(),
                    name,
                    position,
                    parameters,
                    generics: Vec::new(),
                    result: if getter { ty } else { Type::Void },
                    body: self.block()?,
                })
            };
            let slot = if getter {
                &mut field.getter
            } else {
                &mut field.setter
            };
            if slot.replace(accessor).is_some() {
                return Err(Diagnostic::new(position, "duplicate property accessor"));
            }
            if indented && self.take_if(&Kind::Dedent) {
                break;
            }
            if !indented
                && !self.tokens.peek().is_some_and(
                    |token| matches!(&token.kind, Kind::Identifier(s) if s == "get" || s == "set"),
                )
            {
                break;
            }
        }
        if let (Some(a), Some(b)) = (&field.getter, &field.setter)
            && std::mem::discriminant(a) != std::mem::discriminant(b)
        {
            return Err(Diagnostic::new(
                position,
                "property accesses must both be inline or linked",
            ));
        }
        Ok(field)
    }

    pub(super) fn reference_type(&mut self) -> Result<Type, Diagnostic> {
        let at = self.peek().position;
        self.expect(Kind::LeftBracket, "expected '[' after Ref")?;
        let dynamic = self
            .tokens
            .peek()
            .is_some_and(|t| matches!(&t.kind, Kind::Identifier(n) if n == "Dyn"));
        if dynamic {
            self.name()?;
            self.expect(Kind::LeftBracket, "expected '[' after Dyn")?;
        }
        let Type::Class(id) = self.type_name()? else {
            return Err(Diagnostic::new(
                at,
                "a class reference requires a class type",
            ));
        };
        if dynamic {
            self.expect(Kind::RightBracket, "expected ']' after Dyn class")?;
        }
        self.expect(Kind::RightBracket, "expected ']' after Ref class")?;
        Ok(Type::ClassRef(id, dynamic, self.take_if(&Kind::Question)))
    }
}
