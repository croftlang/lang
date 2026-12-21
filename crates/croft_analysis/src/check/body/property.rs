//! The properties of built-in and declared types: `game.snake`, `position.row`.

use croft_syntax::ast::{Expr, ExprKind, Identifier};

use super::no_field::FieldUse;
use super::BodyChecker;
use crate::builtin_members::zero_argument_method;
use crate::facts::MemberKind;
use crate::types::Type;

impl<'c, 'a> BodyChecker<'c, 'a> {
    /// `game.snake`, `position.row`. A built-in method written without
    /// brackets, such as `text.length`, is reported with the brackets put
    /// in, and still gives back what the method does.
    pub(super) fn property(&mut self, inner: &Expr, ty: &Type, field: &Identifier) -> Type {
        let name = field.name.as_str();

        if let Some(found) = zero_argument_method(ty, name) {
            let message = format!(
                "`{name}` is a method, so it takes brackets: `{}.{name}()`",
                receiver_text(inner)
            );
            self.error(message, field.span);

            return found;
        }

        let found = match (ty, name) {
            (Type::Unknown, _) => Some(Type::Unknown),
            (Type::Named(named), _) => self.checker.field_type(named, name),
            _ => None,
        };

        let Some(found) = found else {
            self.error(self.no_field(ty, name, FieldUse::Read), field.span);
            return Type::Unknown;
        };

        let defined = self.field_span(ty, name);
        self.note_member(field, ty, &found, MemberKind::Field, defined);

        found
    }

    /// Whether a value of `ty` has a field called `name`, read without
    /// brackets: a declared type's own field.
    pub(super) fn has_field(&self, ty: &Type, name: &str) -> bool {
        let Type::Named(named) = ty else {
            return false;
        };

        self.checker.field_type(named, name).is_some()
    }
}

/// The receiver as written, for a message that shows the call: `name` in
/// `name.length()`, bracketed when it's an operator: `(a + b).length()`.
pub(super) fn receiver_text(receiver: &Expr) -> String {
    let text = receiver.text();

    // A port function imported on its own, `arguments()`, is read as a call
    // to its port's operation, with the port's name in the operation's
    // place, so it's shown as written.
    if let ExprKind::Call(callee, _) = &receiver.kind {
        if let ExprKind::Field(port, operation) = &callee.kind {
            if port.span == operation.span {
                let prefix = format!("{}.", port.text());

                return text
                    .strip_prefix(&prefix)
                    .map_or(text.clone(), str::to_string);
            }
        }
    }

    match receiver.kind {
        ExprKind::Unary(..) | ExprKind::Binary(..) => format!("({text})"),
        _ => text,
    }
}
