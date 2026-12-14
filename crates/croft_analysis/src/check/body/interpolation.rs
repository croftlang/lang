//! Strings with values put in them: `"Hello, {name}"`. Only text and
//! numbers can go in, the types that have `to_string`, each with format
//! codes after a `:` if it likes, as in `"{energy:.9}"`.

use croft_syntax::ast::{Argument, Expr, ExprKind, InterpolatedPart};
use croft_syntax::Span;

use super::property::receiver_text;
use super::BodyChecker;
use crate::facts::FormatCodesUse;
use crate::formatting::read_format;
use crate::symbols::SymbolKind;
use crate::types::Type;

impl<'c, 'a> BodyChecker<'c, 'a> {
    /// Checks each value put in a string, which must be text or a number,
    /// and the format codes after it, which must suit its type. The whole
    /// is a `String`.
    pub(super) fn interpolation(&mut self, parts: &[InterpolatedPart]) -> Type {
        for part in parts {
            let InterpolatedPart::Value(value, codes) = part else {
                continue;
            };

            let ty = self.expr(value, None);

            if !can_go_in_text(&ty) {
                let message = self.not_text_message(value, &ty);
                self.error(message, value.span);
            }

            if let Some(codes) = codes {
                let length = codes.text.chars().count();
                self.format_codes(&codes.text, &ty, (codes.span, length));
            }
        }

        Type::String
    }

    /// `value.format(codes)` on text or a number of type `ty`: the codes
    /// must be a string written in the call, so the compiler can read them
    /// and work out how long the text can be. The result is a `String`.
    pub(super) fn format_method(
        &mut self,
        ty: &Type,
        arguments: &[Argument],
        span: Span,
    ) -> Option<Type> {
        let reported = self.checker.errors.len();
        self.fixed("format", arguments, &[Type::String], Type::String, span)?;

        // An argument of the wrong type, or the wrong number of them, has
        // been reported already.
        let [argument] = arguments else {
            return Some(Type::String);
        };

        if self.checker.errors.len() > reported {
            return Some(Type::String);
        }

        match &argument.value.kind {
            ExprKind::String(codes) if codes.is_empty() => self.error(
                "`format` needs some codes, such as `format(\">8\")`.".to_string(),
                argument.value.span,
            ),
            ExprKind::String(codes) => {
                // The codes are hovered over with their quotes.
                let length = codes.chars().count() + 2;
                self.format_codes(codes, ty, (argument.value.span, length))
            }
            _ => self.error(
                "`format` takes its codes as a string written in the call, such as \
                 `format(\".2\")`, so the compiler can work out how long the text can be."
                    .to_string(),
                argument.value.span,
            ),
        }

        Some(Type::String)
    }

    /// Reports format codes that don't read, or that a value of `ty` can't
    /// take, where they're written, `length` characters from `span`, and
    /// notes them there for editors.
    fn format_codes(&mut self, codes: &str, ty: &Type, (span, length): (Span, usize)) {
        if let Err(message) = read_format(codes, ty) {
            self.error(message, span);
        }

        self.checker.facts.formats.push(FormatCodesUse {
            span,
            length,
            codes: codes.to_string(),
            ty: ty.clone(),
        });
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
