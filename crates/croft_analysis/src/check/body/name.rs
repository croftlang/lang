//! Names, fields, records and `with`.

use croft_syntax::ast::{ExprId, Identifier, Path};
use croft_syntax::Span;

use super::BodyChecker;
use crate::facts::Meaning;
use crate::types::Type;

impl<'c, 'a> BodyChecker<'c, 'a> {
    /// The type of a bare name: a local name, a field of the adapter, `Unit`,
    /// `None`, or a declaration.
    pub(super) fn name(
        &mut self,
        id: Option<ExprId>,
        name: &str,
        span: Span,
        expected: Option<&Type>,
    ) -> Type {
        if let Some(local) = self.local(name) {
            let (ty, defined) = (local.ty.clone(), local.defined);

            if matches!(ty, Type::Next(_)) && !self.passing_next {
                let message = format!(
                    "`{name}` runs the rest of the chain, so it can only be called, as in \
                     `{name}(...)`, or passed on as the last argument to a function that takes a \
                     `Next`"
                );
                self.error(message, span);
            }

            self.note(id, Meaning::Local);
            self.note_local(name, &ty, span, defined);
            return ty;
        }

        if let Some(ty) = self.captured(id, name, span) {
            return ty;
        }

        match name {
            "Unit" => {
                self.note(id, Meaning::Unit);
                return Type::Unit;
            }
            "None" => {
                self.note(id, Meaning::NoneValue);

                self.checker.facts.builtins.push(crate::facts::BuiltinName {
                    span,
                    name: name.to_string(),
                    from: None,
                });

                return Type::option(Type::Unknown);
            }
            _ => {}
        }

        let path = Path {
            segments: vec![Identifier {
                name: name.to_string(),
                span,
            }],
        };

        if let Some(ty) = self.type_path(id, &path, expected) {
            return ty;
        }

        self.error(format!("can't find `{name}` here"), span);

        Type::Unknown
    }

    /// A name a body binds, such as a parameter or a `let`, can't share a
    /// name with a `let mut` of its module, which is read and changed by its
    /// plain name too: the body would read the new name, so the module's
    /// would be hidden. `what` says what the name is ("parameter").
    pub(super) fn check_hides_module_let(&mut self, name: &str, span: Span, what: &str) {
        let context = self.scope.context;

        if (context.consts.iter()).any(|value| value.mutable && value.name.name == name) {
            let message = format!(
                "module `{module}` has a `let mut` named `{name}`, so in this function `{name}` \
                 would mean the {what} and the module's `{name}` couldn't be read: give the \
                 {what} a different name",
                module = context.name.name
            );

            self.error(message, span);
        }
    }
}
