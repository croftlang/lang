//! Failing: `?` passes a failure up, and `or` fails with a chosen error.

use croft_syntax::ast::{Expr, ExprKind};
use croft_syntax::Span;

use super::{BodyChecker, BodyKind};
use crate::symbols::SymbolKind;
use crate::types::{Resolved, Type};

impl<'c, 'a> BodyChecker<'c, 'a> {
    /// `value?`: the success value, or fail with the value's error.
    pub(super) fn try_value(&mut self, inner: &Expr) -> Type {
        match self.expr(inner, None) {
            Type::Result(value, error) => {
                self.check_error_passes(&error, inner.span);
                *value
            }
            Type::Unknown => Type::Unknown,
            Type::Named(named) if self.made_cant_fail(inner, &named) => {
                self.error(cant_fail("`?`", &named.name), inner.span);
                Type::Named(named)
            }
            other => {
                self.error(format!("`?` needs a `Result`, found `{other}`"), inner.span);
                Type::Unknown
            }
        }
    }

    /// `value or Error`: the success value, or fail with `Error` instead.
    /// Works on a `Result`, an `Option`, and a `Bool` check.
    pub(super) fn or_else(&mut self, value: &Expr, error: &Expr) -> Type {
        let found = self.expr(value, None);

        self.check_failure(error);

        match found {
            Type::Result(value, _) | Type::Option(value) => *value,
            Type::Bool => Type::Unit,
            Type::Unknown => Type::Unknown,
            Type::Named(named) if self.made_cant_fail(value, &named) => {
                self.error(cant_fail("`or`", &named.name), value.span);
                Type::Named(named)
            }
            other => {
                self.error(
                    format!("`or` needs a `Result`, `Option` or `Bool`, found `{other}`"),
                    value.span,
                );

                Type::Unknown
            }
        }
    }

    /// The error after `or`, which the body must be able to fail with.
    pub(super) fn check_failure(&mut self, error: &Expr) {
        let expected = self.error.clone();
        let found = self.expr(error, expected.as_ref());
        let is_error =
            matches!(&found, Type::Named(n) if self.checker.is_error_type(n)) || found.is_unknown();

        if !is_error {
            self.error(
                format!("expected an error after `or`, found `{found}`"),
                error.span,
            );

            return;
        }

        self.check_error_passes(&found, error.span);
    }

    /// Whether the body's own error type can carry `error` up.
    pub(super) fn check_error_passes(&mut self, error: &Type, span: Span) {
        match self.error.clone() {
            None if !matches!(self.kind, BodyKind::Policy) => {
                self.error("this body can't fail: give it a `Result` return type", span);
            }
            Some(own) if !self.checker.accepts(&own, error) => {
                let missing = match error {
                    Type::Errors(errors) => {
                        let missing = errors
                            .iter()
                            .filter(|e| !self.checker.accepts(&own, e))
                            .cloned();

                        Type::Errors(missing.collect())
                    }
                    other => other.clone(),
                };

                // The domain body takes any error, so what is missing isn't one.
                if own.is_any_error() {
                    let message =
                        format!("`{missing}` isn't an error, so the domain body can't pass it up");
                    self.error(message, span);

                    return;
                }

                let message =
                    format!("`{own}` doesn't include `{missing}`, so it can't be passed up here");
                self.error(message, span);
            }
            _ => {}
        }
    }
}

impl<'c, 'a> BodyChecker<'c, 'a> {
    /// Whether `value`, of type `named`, is an `issue` or factory call on an
    /// aggregate that can't fail, which gives back the aggregate itself.
    pub(super) fn made_cant_fail(&self, value: &Expr, named: &Resolved) -> bool {
        named.kind == SymbolKind::Aggregate
            && matches!(value.kind, ExprKind::Issue(_) | ExprKind::Call(..))
            && self.checker.never_fails(named)
    }
}

/// Why `operator` doesn't go after a command or factory of `aggregate`,
/// which can't fail.
pub(super) fn cant_fail(operator: &str, aggregate: &str) -> String {
    format!(
        "{operator} needs something that can fail, but `{aggregate}` has no errors or invariants, so its commands and factories give back the `{aggregate}` itself: take out the {operator}"
    )
}
