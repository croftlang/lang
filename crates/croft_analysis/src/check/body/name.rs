//! Names, fields, records and `with`.

use croft_syntax::ast::{ExprId, Identifier, Path};
use croft_syntax::Span;

use super::{BodyChecker, BodyKind};
use crate::facts::{Meaning, MemberKind};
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

        if let Some(ty) = self.own_field(name) {
            self.note(id, Meaning::OwnField);
            self.note_own_field(name, span, &ty);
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

        if let Some(called) = self.called_port_name(name) {
            let message = format!("can't find `{name}` here: `calls` names it `{called}`");
            self.error(message, span);
            return Type::Unknown;
        }

        self.error(format!("can't find `{name}` here"), span);

        Type::Unknown
    }

    /// Records the use of a field of the adapter.
    pub(super) fn note_own_field(&mut self, name: &str, span: Span, ty: &Type) {
        let BodyKind::Adapter(adapter) = self.kind else {
            return;
        };

        let (owner, fields) = (&adapter.name.name, &adapter.fields);

        let defined = fields
            .iter()
            .find(|f| f.name.name == name)
            .map(|f| f.name.span);

        let context = &self.scope.context.name.name;

        let receiver = self
            .checker
            .lookup(context, owner)
            .map_or(Type::Unknown, Type::Named);

        let member = Identifier {
            name: name.to_string(),
            span,
        };

        self.note_member(&member, &receiver, ty, MemberKind::Field, defined);
    }

    /// A name an adapter operation binds, such as a parameter or a
    /// `let`, can't share a name with one of the fields the body can read and
    /// `set`: the body would read the new name, so the field is hidden while
    /// `set` still changes it. `what` says what the name is ("parameter").
    pub(super) fn check_hides_field(&mut self, name: &str, span: Span, what: &str) {
        let context = self.scope.context;

        // A module's `let mut` is read and changed by its plain name too.
        if (context.consts.iter()).any(|value| value.mutable && value.name.name == name) {
            let message = format!(
                "module `{module}` has a `let mut` named `{name}`, so in this function `{name}` \
                 would mean the {what} and the module's `{name}` couldn't be read: give the \
                 {what} a different name",
                module = context.name.name
            );

            self.error(message, span);
            return;
        }

        let BodyKind::Adapter(adapter) = self.kind else {
            return;
        };

        let (owner, fields) = (&adapter.name.name, &adapter.fields);

        if !fields.iter().any(|field| field.name.name == name) {
            return;
        }

        let message = format!(
            "`{owner}` has a field named `{name}`, so in this operation `{name}` would mean the \
             {what} and the field couldn't be read: give the {what} a different name"
        );

        self.error(message, span);
    }

    /// A field of the adapter.
    pub(super) fn own_field(&self, name: &str) -> Option<Type> {
        let BodyKind::Adapter(adapter) = self.kind else {
            return None;
        };

        let field = (adapter.fields.iter()).find(|field| field.name.name == name)?;

        Some(self.checker.lower_type(&self.scope, &field.ty))
    }
}
