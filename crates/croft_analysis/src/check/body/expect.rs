//! Checking an expression against the type it must have.

use croft_syntax::ast::{Expr, ExprKind, Statement};

use super::BodyChecker;
use crate::types::Type;

impl<'c, 'a> BodyChecker<'c, 'a> {
    /// Checks an expression against the type it must have, and reports a mismatch.
    pub(super) fn expect(&mut self, value: &Expr, expected: &Type) -> Type {
        let found = self.expr(value, Some(expected));

        if !self.accepts(expected, &found, value) {
            self.error(mismatch(expected, &found), given_back(value).span);
        }

        found
    }

    /// Like `Checker::accepts`, and a whole-number literal also counts as an
    /// identity built on `Int`, so `const FIRST_ROOM: RoomId = 1` works, and
    /// any literal as a single-value type around its type.
    pub(super) fn accepts(&mut self, expected: &Type, found: &Type, value: &Expr) -> bool {
        // An identity with a mistake of its own, already reported, takes
        // anything, as an unknown type does.
        if let Some(identity) = expected.named(&[crate::symbols::SymbolKind::Identity]) {
            if self.checker.is_faulty(&identity.context, &identity.name) {
                return true;
            }
        }

        let is_int_literal = matches!(value.kind, croft_syntax::ast::ExprKind::Int(_));

        if is_int_literal && found == &Type::Int && self.checker.is_int_identity(expected) {
            return true;
        }

        // A literal is also a single-value type around its type: `let best: Score = 100`.
        let is_literal = matches!(
            value.kind,
            ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::String(_) | ExprKind::Bool(_)
        );

        if let Some(inner) = self.checker.single_value_inner(expected) {
            if is_literal && self.checker.accepts(&inner, found) {
                self.checker.facts.wanted.insert(value.id, expected.clone());
                return true;
            }
        }

        self.checker.accepts(expected, found)
    }
}

/// The value an expression gives back, where a wrong type is reported: the
/// last line of a block, inside any blocks it is in, as other languages
/// point at the value returned rather than the block's `{`.
pub(super) fn given_back(value: &Expr) -> &Expr {
    let ExprKind::Block(statements) = &value.kind else {
        return value;
    };

    match statements.last() {
        Some(Statement::Expr(last)) => given_back(last),
        _ => value,
    }
}

/// The message for a value of type `found` where `expected` is wanted. The
/// domain body's error type has no name, so it's never shown: the domain body
/// must end with `Unit`, and anything it fails with must be an error.
pub(super) fn mismatch(expected: &Type, found: &Type) -> String {
    if expected.is_domain_result() {
        // `Ok(5)` takes its error type from the domain body, so only its value is shown.
        let found = match found {
            Type::Result(value, error) if error.is_any_error() => value,
            other => other,
        };

        return format!("the domain body must end with `Unit`, found `{found}`");
    }

    if expected.is_any_error() {
        return format!("expected an error, found `{found}`");
    }

    format!("expected `{expected}`, found `{found}`")
}
