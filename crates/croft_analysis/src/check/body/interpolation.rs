//! Strings with values put in them: `"Hello, {name}"`. Only text and
//! numbers can go in, the types that have `to_string`.

use croft_syntax::ast::{Expr, InterpolatedPart};

use super::property::receiver_text;
use super::BodyChecker;
use crate::symbols::SymbolKind;
use crate::types::Type;

impl<'c, 'a> BodyChecker<'c, 'a> {
    /// Checks each value put in a string, which must be text or a number.
    /// The whole is a `String`.
    pub(super) fn interpolation(&mut self, parts: &[InterpolatedPart]) -> Type {
        for value in parts.iter().filter_map(InterpolatedPart::value) {
            let ty = self.expr(value, None);

            if !can_go_in_text(&ty) {
                let message = self.not_text_message(value, &ty);
                self.error(message, value.span);
            }
        }

        Type::String
    }

    /// Why `value`, of type `ty`, can't go in a string, and what to put in
    /// instead: one of its fields, when it has one that can.
    fn not_text_message(&self, value: &Expr, ty: &Type) -> String {
        let written = receiver_text(value);
        let start = format!(
            "`{}` is a `{ty}`, which can't be put in a string.",
            value.text()
        );

        match self.field_for_text(ty) {
            Some(field) => {
                format!(
                    "{start} Put in one of its fields instead, such as `{{{written}.{field}}}`."
                )
            }
            None => format!("{start} Only text and numbers can."),
        }
    }

    /// The first field of a value of `ty` that could go in a string: an
    /// identity's number, or a record's first text or number field.
    fn field_for_text(&self, ty: &Type) -> Option<String> {
        let Type::Named(named) = ty else {
            return None;
        };

        if named.kind == SymbolKind::Identity {
            return self
                .checker
                .identity_inner(named)
                .filter(|(inner, _)| can_go_in_text(inner))
                .map(|_| "value".to_string());
        }

        (self.checker.fields_of(named)?.iter())
            .map(|field| field.name.name.as_str())
            .find(|field| {
                (self.checker.field_type(named, field)).is_some_and(|ty| can_go_in_text(&ty))
            })
            .map(str::to_string)
    }
}

/// Whether a value of `ty` can be put in a string: text or a number, which
/// have `to_string`. An unknown type has been reported already.
fn can_go_in_text(ty: &Type) -> bool {
    matches!(
        ty,
        Type::String | Type::Int | Type::Float | Type::Decimal(_) | Type::Unknown
    )
}
