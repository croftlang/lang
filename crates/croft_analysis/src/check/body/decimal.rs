//! `Decimal<N>`: literals typed by where they go, and arithmetic with rounding.

use croft_syntax::ast::{BinaryOp, Expr};
use croft_syntax::Span;

use super::BodyChecker;
use crate::check::known::{fits, Known};
use crate::types::Type;

impl<'c, 'a> BodyChecker<'c, 'a> {
    /// `2.50` is a `Decimal<2>` where one is expected, and a `Float` anywhere else.
    pub(super) fn float(&mut self, text: &str, span: Span, expected: Option<&Type>) -> Type {
        let Some(Type::Decimal(places)) = expected else {
            self.float_literal(text, span);
            return Type::Float;
        };

        // An exponent moves the point, so `1.5e-3` has four places. One
        // too far to write out has more places than any `Decimal`, or is
        // too large for one.
        let written = match croft_syntax::number::written_out(text) {
            Some(digits) => digits.split_once('.').map_or(0, |(_, after)| after.len()),
            None if text.contains("e-") || text.contains("E-") => usize::MAX,
            None => 0,
        };

        if written > *places as usize {
            let message = format!("`{text}` has more than {places} decimal places");
            self.error(message, span);
            return Type::Decimal(*places);
        }

        // A literal too long for 128 bits gives no units at all, and is
        // further still from fitting in 32.
        let units = Known::decimal(text).and_then(|known| match known {
            Known::Number {
                units,
                places: given,
            } => units.checked_mul(10_i128.checked_pow(places.checked_sub(given)?)?),
            _ => None,
        });

        if !units.is_some_and(fits) {
            let message = format!("`{text}` doesn't fit in 32 bits as a `Decimal<{places}>`");
            self.error(message, span);
        }

        Type::Decimal(*places)
    }

    /// Reports a `Float` literal a C `double` can't hold: one past its
    /// largest value, or one so close to 0 that it would come out as 0.
    fn float_literal(&mut self, text: &str, span: Span) {
        let digits: String = text.chars().filter(|c| *c != '_').collect();

        let Ok(number) = digits.parse::<f64>() else {
            return;
        };

        if number.is_infinite() {
            let message =
                format!("`{text}` is too large for a `Float`, which holds up to about 1.8e308");
            self.error(message, span);
            return;
        }

        let mantissa = digits.split(['e', 'E']).next().unwrap_or_default();
        let written_zero = mantissa.chars().all(|c| c == '0' || c == '.');

        if number == 0.0 && !written_zero {
            let message = format!(
                "`{text}` is too close to 0 for a `Float`, which holds nothing closer than about 4.9e-324: write `0.0` instead"
            );
            self.error(message, span);
        }
    }

    /// Arithmetic where either side is a `Decimal`, or `None` if neither is.
    /// A `Decimal` works with an `Int` or a `Decimal` of the same places, and
    /// gives the `Decimal` back. Multiplying and dividing two `Decimal`s, or
    /// dividing by an `Int`, rounds half to even. `decimal` is the `Decimal`
    /// expected of the whole. There every whole number is made that
    /// `Decimal` before the arithmetic, so `10 / 4` and `total / count` are
    /// worked out as `Decimal`s, and a literal on the right is read as one:
    /// `2 - 0.01`.
    pub(super) fn decimal_arithmetic(
        &mut self,
        op: BinaryOp,
        left_type: &Type,
        (left, right): (&Expr, &Expr),
        decimal: Option<&Type>,
    ) -> Option<Type> {
        let left_type = match (left_type, decimal) {
            (Type::Int, Some(decimal)) => decimal,
            _ => left_type,
        };

        let right_expected = match left_type {
            Type::Decimal(_) => Some(left_type),
            Type::Int => None,
            _ => return None,
        };

        let right_type = self.expr(right, right_expected);

        self.join_decimal(op, left_type, &right_type, (left, right))
    }

    /// Arithmetic where either side is a `Decimal`, once both sides are
    /// checked, or `None` if neither is and the left isn't an `Int`. An
    /// `Int` on the left takes only an `Int` or a `Decimal` on the right.
    pub(super) fn join_decimal(
        &mut self,
        op: BinaryOp,
        left_type: &Type,
        right_type: &Type,
        (left, right): (&Expr, &Expr),
    ) -> Option<Type> {
        let decimal = match (left_type, right_type) {
            (Type::Decimal(a), Type::Decimal(b)) if a == b => *a,
            (Type::Decimal(places), Type::Int) => *places,
            (Type::Int, Type::Decimal(places)) => *places,
            (Type::Int, _) => return self.whole_number_arithmetic(right_type, right),
            (Type::Decimal(_), _) => {
                let message = format!("expected `{left_type}`, found `{right_type}`");
                self.error(message, right.span);
                return Some(left_type.clone());
            }
            _ => return None,
        };

        let joined = Type::Decimal(decimal);

        if op == BinaryOp::Remainder {
            self.error("a `Decimal` has no remainder", left.span);
        }

        if op == BinaryOp::Divide && *left_type == Type::Int {
            self.error("only a `Decimal` can be divided by a `Decimal`", left.span);
        }

        Some(joined)
    }

    /// `Int` arithmetic, once the right side has already been checked.
    fn whole_number_arithmetic(&mut self, right_type: &Type, right: &Expr) -> Option<Type> {
        if !self.accepts(&Type::Int, right_type, right) {
            let message = format!("expected `Int`, found `{right_type}`");
            self.error(message, right.span);
        }

        Some(Type::Int)
    }
}
