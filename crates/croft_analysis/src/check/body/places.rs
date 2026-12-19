//! What `croft check` knows of a place given to a list method, and of the
//! list: the values the place can be, from what's known of the names in it,
//! and the most items the list can hold, from its `Length`. Also the values
//! a whole number matched by a `match` can be.
//!
//! A whole-number `let` that's never `set` can be what its value can be,
//! such as the `Range` on the result of the function or port operation it's
//! given (see `call_results.rs`), kept to its own `Range` too. Code
//! generation keeps it in the C type that holds those values, by the same
//! rule.

use croft_syntax::ast::{BinaryOp, ConstraintUse, Expr, ExprKind, UnaryOp};

use super::{BodyChecker, BodyKind};
use crate::builtin_members::zero_argument_method;
use crate::check::evaluate::Bindings;
use crate::check::known::Known;
use crate::check::room::{Place, Room};
use crate::check::Scope;
use crate::facts::Meaning;
use crate::types::Type;

impl<'c, 'a> BodyChecker<'c, 'a> {
    /// Every value `place`, a whole number, can be, when that's known: a
    /// value known now, a name with a `Range` whose ends are known, such as a
    /// loop's counter, a `let` that's never `set` (see `let_range`), a field
    /// or a call (see `value_range`), `+`, `-` and `*` on them, or `%` (see
    /// `remainder_range`).
    pub(super) fn place_of(&self, place: &Expr) -> Option<Place> {
        let (low, high) = self.whole_range(place)?;

        Some(Place::between(&place.text(), low, high))
    }

    /// The lowest and highest values `value` can be, when they're known.
    fn whole_range(&self, value: &Expr) -> Option<(i128, i128)> {
        if let Some(Known::Number { units, places: 0 }) = self.known_local_value(value) {
            return Some((units, units));
        }

        match &value.kind {
            ExprKind::Name(name) => {
                let local = self.local(name)?;
                (local.range).or_else(|| self.range_in(&local.constraints))
            }
            ExprKind::Unary(UnaryOp::Negate, operand) => {
                let (low, high) = self.value_range(operand)?;
                Some((high.checked_neg()?, low.checked_neg()?))
            }
            ExprKind::Binary(BinaryOp::Remainder, left, right) => self.remainder_range(left, right),
            ExprKind::Binary(op, left, right) => {
                let (left, right) = (self.value_range(left)?, self.value_range(right)?);

                match op {
                    BinaryOp::Add => {
                        Some((left.0.checked_add(right.0)?, left.1.checked_add(right.1)?))
                    }
                    BinaryOp::Subtract => {
                        Some((left.0.checked_sub(right.1)?, left.1.checked_sub(right.0)?))
                    }
                    BinaryOp::Multiply => {
                        let ends = [
                            left.0.checked_mul(right.0)?,
                            left.0.checked_mul(right.1)?,
                            left.1.checked_mul(right.0)?,
                            left.1.checked_mul(right.1)?,
                        ];

                        Some((*ends.iter().min()?, *ends.iter().max()?))
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// The values `left % right` can be when `left` is never below 0 and
    /// `right` is a number above 0 known now: from 0 to one less than
    /// `right`, or to `left`'s highest when that's lower. `left` is never
    /// below 0 when its lowest value is known and isn't, or it's a length.
    fn remainder_range(&self, left: &Expr, right: &Expr) -> Option<(i128, i128)> {
        let divisor = match self.known_local_value(right) {
            Some(Known::Number { units, places: 0 }) if units >= 1 => units,
            _ => return None,
        };

        let highest = match self.value_range(left) {
            Some((low, high)) if low >= 0 => high.min(divisor - 1),
            Some(_) => return None,
            None if self.is_length(left) => divisor - 1,
            None => return None,
        };

        Some((0, highest))
    }

    /// Whether `value` is the `length()` of a string, `Bytes`, list, map or
    /// set, which is never below 0.
    fn is_length(&self, value: &Expr) -> bool {
        let ExprKind::Call(callee, arguments) = &value.kind else {
            return false;
        };

        let ExprKind::Field(receiver, method) = &callee.kind else {
            return false;
        };

        let facts = &self.checker.facts;

        if !arguments.is_empty()
            || method.name != "length"
            || facts.meaning(value.id) != Some(&Meaning::Method)
        {
            return false;
        }

        (facts.types.get(&receiver.id))
            .is_some_and(|ty| zero_argument_method(ty, "length").is_some())
    }

    /// The lowest and highest values `value`, a whole number, can be, when
    /// they're known: from what's known of the names in it, as for a place,
    /// from the `Range` on the field it reads, as `crates` or
    /// `shipment.crates`, or from the `Range` on the result of the function
    /// or port operation it calls, which checks its result against it.
    pub(super) fn value_range(&self, value: &Expr) -> Option<(i128, i128)> {
        if let Some(range) = self.whole_range(value) {
            return Some(range);
        }

        match &value.kind {
            ExprKind::Name(name) => {
                let fields = match self.kind {
                    BodyKind::Command(aggregate) => &aggregate.fields,
                    BodyKind::Adapter(adapter) => &adapter.fields,
                    _ => return None,
                };

                let field = fields.iter().find(|field| field.name.name == *name)?;
                self.declared_range(&self.scope, &field.constraints)
            }
            ExprKind::Field(owner, field) => {
                let Some(Type::Named(named)) = self.checker.facts.types.get(&owner.id) else {
                    return None;
                };

                let fields = self.checker.fields_of(named)?;
                let declared = fields.iter().find(|f| f.name.name == field.name)?;

                let scope = self.checker.scope_of(named);
                self.declared_range(&scope, &declared.constraints)
            }
            ExprKind::Call(..) => self.call_range(value),
            _ => None,
        }
    }

    /// The lowest and highest values `call` can give back, from the `Range`
    /// on its result, when every call keeps to it.
    fn call_range(&self, call: &Expr) -> Option<(i128, i128)> {
        let ExprKind::Call(callee, _) = &call.kind else {
            return None;
        };

        let facts = &self.checker.facts;

        if let Some(Meaning::Declared(found)) = facts.meaning(call.id) {
            let decl = self.checker.checked_result(found)?;
            let scope = self.checker.scope_of(found);

            return self.declared_range(&scope, &decl.return_constraints);
        }

        let ExprKind::Field(receiver, operation) = &callee.kind else {
            return None;
        };

        if facts.meaning(call.id) != Some(&Meaning::Method) {
            return None;
        }

        let Some(Type::Port(port)) = facts.types.get(&receiver.id) else {
            return None;
        };

        let constraints = (self.checker).operation_result_constraints(port, &operation.name)?;
        let scope = self.checker.scope_of(port);

        self.declared_range(&scope, constraints)
    }

    /// The lowest and highest values a whole-number `let` with
    /// `constraints` that's never `set` can be: those `value` can be, and
    /// once its check has run, only those its own `Range` allows too.
    pub(super) fn let_range(
        &self,
        value: &Expr,
        constraints: &[ConstraintUse],
    ) -> Option<(i128, i128)> {
        let given = self.value_range(value);
        let declared = self.range_in(constraints);

        match (given, declared) {
            (Some(given), Some(declared)) => {
                let (low, high) = (given.0.max(declared.0), given.1.min(declared.1));
                Some(if low <= high { (low, high) } else { given })
            }
            (given, declared) => given.or(declared),
        }
    }

    /// The ends of the built-in `Range` among `constraints`, written in
    /// `scope`, when they're known now.
    fn declared_range(&self, scope: &Scope, constraints: &[ConstraintUse]) -> Option<(i128, i128)> {
        let range = (constraints.iter())
            .find(|constraint| !constraint.each && constraint.name.text() == "Range")?;

        let [low, high] = range.arguments.as_slice() else {
            return None;
        };

        let whole = |end: &Expr| match self.checker.known_value(scope, &Bindings::new(), end) {
            Some(Known::Number { units, places: 0 }) => Some(units),
            _ => None,
        };

        let (low, high) = (whole(low)?, whole(high)?);

        (low <= high).then_some((low, high))
    }

    /// The ends of the built-in `Range` among `constraints`, when they're
    /// known now.
    fn range_in(&self, constraints: &[ConstraintUse]) -> Option<(i128, i128)> {
        let range = (constraints.iter())
            .find(|constraint| !constraint.each && constraint.name.text() == "Range")?;

        let [low, high] = range.arguments.as_slice() else {
            return None;
        };

        let whole = |end: &Expr| match self.known_local_value(end) {
            Some(Known::Number { units, places: 0 }) => Some(units),
            _ => None,
        };

        let (low, high) = (whole(low)?, whole(high)?);

        (low <= high).then_some((low, high))
    }

    /// The most items `list` can hold, when it's a name or a field with a
    /// `Length` known now.
    pub(super) fn room_of(&self, list: &Expr) -> Option<Room> {
        match &list.kind {
            ExprKind::Name(name) => {
                if let Some(local) = self.local(name) {
                    return self.checker.room_in(&self.scope, &local.constraints);
                }

                let fields = match self.kind {
                    BodyKind::Command(aggregate) => &aggregate.fields,
                    BodyKind::Adapter(adapter) => &adapter.fields,
                    _ => return None,
                };

                let field = fields.iter().find(|field| field.name.name == *name)?;
                self.checker.room_in(&self.scope, &field.constraints)
            }
            ExprKind::Field(owner, field) => {
                let Some(Type::Named(named)) = self.checker.facts.types.get(&owner.id) else {
                    return None;
                };

                let fields = self.checker.fields_of(named)?;
                let declared = fields.iter().find(|f| f.name.name == field.name)?;

                let scope = self.checker.scope_of(named);
                self.checker.room_in(&scope, &declared.constraints)
            }
            _ => None,
        }
    }

    /// Keeps `constraints`, written on the local name `name` just bound, as
    /// a parameter's or a loop counter's, so places worked out from it, and
    /// lists given to it, are known as far as they allow.
    pub(super) fn keep_constraints(&mut self, name: &str, constraints: &[ConstraintUse]) {
        let local = (self.locals.last_mut()).and_then(|scope| scope.get_mut(name));

        if let Some(local) = local {
            local.constraints = constraints.to_vec();
        }
    }
}
