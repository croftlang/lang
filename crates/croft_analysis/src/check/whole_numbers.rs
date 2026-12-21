//! Whole numbers worked out at compile time from literals, constants and
//! calls to `std.numbers`, as `croft check` works them out.

use croft_syntax::ast::{Argument, BinaryOp, Expr, ExprKind, Identifier, Path, UnaryOp};

use super::data::expr_path;
use super::known::Known;
use super::numbers::number_function;
use super::{Checker, Scope};
use crate::standard::standard_context_of;
use crate::symbols::SymbolKind;

impl<'a> Checker<'a> {
    /// The value of a whole-number expression made of literals, constants
    /// and calls to `std.numbers`' functions, such as `max(300, COLUMNS *
    /// 8)`, looked up from `scope`, or `None` when it isn't one or goes past
    /// the 32 bits of an `Int`. Code generation writes a constant made this
    /// way as a number.
    pub(super) fn whole_number(&self, scope: &Scope, value: &Expr) -> Option<i64> {
        self.worked_out(scope, value, &mut Vec::new())
    }

    /// The value of `value`, as `whole_number` gives it. `using` holds the context
    /// and name of each constant whose value is being worked out on the way
    /// here, so one that comes back round to itself has no value instead of
    /// never ending. `croft check` reports those circles, but code
    /// generation reads constants through here too.
    ///
    /// Each constant's value is kept once it's worked out, so one read many
    /// times, such as `A` in `const B: Int = A + A`, is worked out once. It
    /// doesn't depend on the way here: a constant that comes back round
    /// on the way has no value, and nor has every constant in that circle.
    fn worked_out(
        &self,
        scope: &Scope,
        value: &Expr,
        using: &mut Vec<(String, String)>,
    ) -> Option<i64> {
        match &value.kind {
            ExprKind::Int(_) if self.is_float(value) => None,
            ExprKind::Binary(..) if self.decimal_places(value).is_some() => None,
            ExprKind::Int(number) => Some(*number),
            ExprKind::Unary(op, operand) => {
                whole_unary(*op, self.worked_out(scope, operand, using)?)
            }
            ExprKind::Binary(op, left, right) => {
                let (left, right) = (
                    self.worked_out(scope, left, using)?,
                    self.worked_out(scope, right, using)?,
                );

                whole_binary(*op, left, right)
            }
            ExprKind::Call(callee, arguments) => {
                self.number_call(scope, (callee, arguments), using, value)
            }
            ExprKind::Name(name) => {
                let path = Path {
                    segments: vec![Identifier {
                        name: name.clone(),
                        span: value.span,
                    }],
                };

                let found = self
                    .find_path(scope, &path)
                    .filter(|f| f.kind == SymbolKind::Const)?;

                let owner = &self.program.contexts[&found.context];
                let constant = owner.consts.iter().find(|c| c.name.name == found.name)?;
                let named = (found.context, found.name);

                if let Some(number) = self.settings.get(&named) {
                    return Some(*number);
                }

                if using.contains(&named) {
                    return None;
                }

                let kept = named.clone();

                if let Some(number) = self.constant_values.borrow().get(&kept) {
                    return *number;
                }

                let scope = Scope {
                    context: owner,
                    service: None,
                    arguments: &[],
                    instance: None,
                };

                using.push(named);
                let number = self.worked_out(&scope, &constant.value, using);
                using.pop();

                self.constant_values.borrow_mut().insert(kept, number);

                number
            }
            _ => None,
        }
    }

    /// A call to one of `std.numbers`' functions, such as `max` or `clamp`,
    /// with whole numbers worked out as `worked_out` does, as `croft check`
    /// works it out. `None` for any other call, a `Decimal` or `Float`, or
    /// one with no answer in 32 bits.
    fn number_call(
        &self,
        scope: &Scope,
        (callee, arguments): (&Expr, &[Argument]),
        using: &mut Vec<(String, String)>,
        value: &Expr,
    ) -> Option<i64> {
        if self.decimal_places(value).is_some() || self.is_float(value) {
            return None;
        }

        let path = expr_path(callee)?;

        // A function of the program's own with the same name is called instead.
        if self.find_path(scope, &path).is_some() {
            return None;
        }

        let name = path.text();

        if standard_context_of(&name) != Some("std.numbers") {
            return None;
        }

        let given: Vec<Known> = (arguments.iter())
            .map(|argument| {
                let number = self.worked_out(scope, &argument.value, using)?;
                Some(Known::int(number))
            })
            .collect::<Option<_>>()?;

        match number_function(&name, &given)? {
            Known::Number { units, places: 0 } => whole(i64::try_from(units).ok()?),
            _ => None,
        }
    }
}

/// `op value` for a whole number, as `croft check` works it out, or `None`
/// when it has no 32-bit answer or isn't arithmetic.
pub fn whole_unary(op: UnaryOp, value: i64) -> Option<i64> {
    match op {
        UnaryOp::Negate => whole(-value),
        UnaryOp::BitNot => Some(!value),
        _ => None,
    }
}

/// `left op right` for whole numbers, as `croft check` works it out, or
/// `None` when it has no 32-bit answer or doesn't give a number.
pub fn whole_binary(op: BinaryOp, left: i64, right: i64) -> Option<i64> {
    match op {
        BinaryOp::Add => whole(left.checked_add(right)?),
        BinaryOp::Subtract => whole(left.checked_sub(right)?),
        BinaryOp::Multiply => whole(left.checked_mul(right)?),
        BinaryOp::Divide => whole(left.checked_div(right)?),
        BinaryOp::Remainder => left.checked_rem(right),
        BinaryOp::BitAnd => Some(left & right),
        BinaryOp::BitOr => Some(left | right),
        BinaryOp::BitXor => Some(left ^ right),
        BinaryOp::ShiftLeft => shifted(left, right, i32::wrapping_shl),
        BinaryOp::ShiftRight => shifted(left, right, i32::wrapping_shr),
        _ => None,
    }
}

/// `number` when it fits the 32 bits of an `Int`. Arithmetic that goes past
/// them is an error `croft check` reports, so it has no value here.
fn whole(number: i64) -> Option<i64> {
    i32::try_from(number).ok().map(i64::from)
}

/// `value` shifted by `amount` as the 32 bits of an `Int` are, through
/// `shift`; `None` for an amount outside 0 to 31.
fn shifted(value: i64, amount: i64, shift: fn(i32, u32) -> i32) -> Option<i64> {
    let amount = u32::try_from(amount).ok().filter(|amount| *amount < 32)?;

    Some(i64::from(shift(i32::try_from(value).ok()?, amount)))
}
