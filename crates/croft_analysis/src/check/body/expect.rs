//! Checking an expression against the type it must have.

use croft_syntax::ast::{BinaryOp, Expr, ExprKind, Statement, UnaryOp};

use super::whole_literal::is_whole_literal;
use super::BodyChecker;
use crate::types::Type;

impl<'c, 'a> BodyChecker<'c, 'a> {
    /// Checks an expression against the type it must have, and reports a mismatch.
    pub(super) fn expect(&mut self, value: &Expr, expected: &Type) -> Type {
        let found = self.expr(value, Some(expected));

        if !self.accepts(expected, &found, value) {
            self.error(mismatch(expected, &found, value), given_back(value).span);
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

/// The message for `value`, of type `found`, where `expected` is wanted. The
/// domain body's error type has no name, so it's never shown: the domain body
/// must end with `Unit`, and anything it fails with must be an error. An
/// `Int` where a `Float` is wanted gets a hint to call `to_float` on it.
pub(super) fn mismatch(expected: &Type, found: &Type, value: &Expr) -> String {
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

    if expected == &Type::Float && found == &Type::Int {
        return format!(
            "expected `Float`, found `Int`: {}",
            to_float_hint(given_back(value))
        );
    }

    format!("expected `{expected}`, found `{found}`")
}

/// The longest expression a hint quotes, counted as it's written before any
/// `.to_float()` goes in, so a long one doesn't bury the message.
const MOST_QUOTED_CHARS: usize = 30;

/// How to make `value` a `Float`. A lone value gets `.to_float()` after it,
/// as in `count.to_float()`. A sum gets it after each `Int` inside, as in
/// `n.to_float() / 4`: the numbers written out there are already `Float`s,
/// and calling it on the answer would divide whole numbers first. A value
/// that's long, or has a block or `match` in it, isn't quoted.
fn to_float_hint(value: &Expr) -> String {
    let written = value.text();
    let suggested = float_text(value);

    if written.contains("...") || written.chars().count() > MOST_QUOTED_CHARS {
        if is_float_sum(value) {
            return "add `.to_float()` to each `Int` in it to use it as a `Float`".to_string();
        }

        return "add `.to_float()` to it to use it as a `Float`".to_string();
    }

    format!("write `{suggested}` to use it as a `Float`")
}

/// Whether `value` stays a sum once it's made a `Float`: `+`, `-`, `*` and
/// `/` work on `Float`s, and so does `-` in front. `%` keeps to whole
/// numbers, as it does where a `Decimal` is expected, so `a % b` is
/// converted as one value.
fn is_float_sum(value: &Expr) -> bool {
    use BinaryOp::*;

    matches!(
        value.kind,
        ExprKind::Binary(Add | Subtract | Multiply | Divide, ..)
            | ExprKind::Unary(UnaryOp::Negate, _)
    )
}

/// `value` written with each `Int` in it made a `Float`: `a.to_float() * 2 +
/// b.to_float()`. Whole-number literals are left as written, since they're
/// already `Float`s where one is expected, and brackets are put back
/// wherever the operators need them.
fn float_text(value: &Expr) -> String {
    if is_whole_literal(value) || !is_float_sum(value) {
        return converted_text(value);
    }

    match &value.kind {
        // `-` binds tighter than any operator, so a sum after it is bracketed.
        ExprKind::Unary(op, operand) => format!("{}{}", op.symbol(), bracketed(operand, u8::MAX)),
        ExprKind::Binary(op, left, right) => {
            let left = bracketed(left, op.precedence());
            let right = bracketed(right, op.precedence() + 1);

            format!("{left} {} {right}", op.symbol())
        }
        _ => converted_text(value),
    }
}

/// One value inside a sum, made a `Float`: a literal as written, and
/// anything else with `.to_float()` after it.
fn converted_text(value: &Expr) -> String {
    if is_whole_literal(value) {
        return value.text();
    }

    format!("{}.to_float()", value.operand_text())
}

/// One side of an operator in a `Float` sum, bracketed when it's still an
/// operator that binds less tightly than `min_precedence`, as in `n * (a +
/// 1)`.
fn bracketed(value: &Expr, min_precedence: u8) -> String {
    let text = float_text(value);

    match &value.kind {
        ExprKind::Binary(op, ..) if is_written_out(value) && op.precedence() < min_precedence => {
            format!("({text})")
        }
        _ => text,
    }
}

/// Whether `value` is still written as an operator once it's made a
/// `Float`, rather than as one value with `.to_float()` after it.
fn is_written_out(value: &Expr) -> bool {
    is_whole_literal(value) || is_float_sum(value)
}
