//! Whole-number literals, such as `10`, `-3`, `0x10` or `1_000`. One is an
//! `Int`, except where a `Float` is expected, where it's a `Float`, as `2.50`
//! is a `Decimal` wherever one is expected. Beside a `Float` in arithmetic or
//! a comparison, a `Float` is expected, so `2 * x` and `0 < x` work. Only a
//! number written out counts: an `Int` variable stays an `Int`.

use croft_syntax::ast::{BinaryOp, Expr, ExprKind, UnaryOp};
use croft_syntax::Span;

use super::BodyChecker;
use crate::facts::WholeFloat;
use crate::types::Type;

impl<'c, 'a> BodyChecker<'c, 'a> {
    /// The type of the whole-number literal `number`: a `Float` where one is
    /// expected, or a single-value type around one, and an `Int` anywhere
    /// else. Only an `Int` has to fit in 32 bits.
    pub(super) fn whole_number(
        &mut self,
        number: i64,
        span: Span,
        expected: Option<&Type>,
    ) -> Type {
        if expected.is_some_and(|ty| self.takes_float(ty)) {
            let literal = WholeFloat { span, number };
            self.checker.facts.whole_floats.push(literal);
            return Type::Float;
        }

        self.check_int_literal(number, span);

        Type::Int
    }

    /// Whether a whole-number literal written where `ty` is expected is a
    /// `Float`: `ty` is one, or a single-value type around one.
    pub(super) fn takes_float(&self, ty: &Type) -> bool {
        *ty == Type::Float || self.checker.single_value_inner(ty) == Some(Type::Float)
    }

    /// Checks both sides of `left op right` when `left` is made only of
    /// whole-number literals and `right` isn't. Then `right` is checked
    /// first and decides what the literals are, so in `2 * x` and `0 < x`
    /// with a `Float` `x` they're `Float`s, and beside a `Decimal` the
    /// arithmetic among them is worked out as that `Decimal`, so `10 / 4 *
    /// price` takes 2.50 of `price`. Gives the types of both sides, or
    /// `None`, having checked nothing, for any other `left`.
    pub(super) fn literal_beside(&mut self, left: &Expr, right: &Expr) -> Option<(Type, Type)> {
        if !is_whole_literal(left) || is_whole_literal(right) {
            return None;
        }

        let right_type = self.expr(right, None);
        let expected = matches!(right_type, Type::Float | Type::Decimal(_)).then_some(&right_type);
        let left_type = self.expr(left, expected);

        Some((left_type, right_type))
    }
}

/// Whether `value` is made only of whole-number literals: `10`, `-1`, or
/// arithmetic on them such as `60 * 60`.
pub(super) fn is_whole_literal(value: &Expr) -> bool {
    use BinaryOp::*;

    match &value.kind {
        ExprKind::Int(_) => true,
        ExprKind::Unary(UnaryOp::Negate, operand) => is_whole_literal(operand),
        ExprKind::Binary(Add | Subtract | Multiply | Divide | Remainder, left, right) => {
            is_whole_literal(left) && is_whole_literal(right)
        }
        _ => false,
    }
}
