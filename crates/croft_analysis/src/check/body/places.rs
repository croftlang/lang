//! What `croft check` knows of a place given to a list method, and of the
//! list: the values the place can be, from what's known of the names in it,
//! and the most items the list can hold, from its `Length`. Also the values
//! a whole number matched by a `match` can be.

use croft_syntax::ast::{BinaryOp, ConstraintUse, Expr, ExprKind, UnaryOp};

use super::{BodyChecker, BodyKind};
use crate::check::evaluate::Bindings;
use crate::check::known::Known;
use crate::check::room::{Place, Room};
use crate::check::Scope;
use crate::types::Type;

impl<'c, 'a> BodyChecker<'c, 'a> {
    /// Every value `place`, a whole number, can be, when that's known: a
    /// value known now, a name with a `Range` whose ends are known, such as a
    /// loop's counter, or `+`, `-` and `*` on them.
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
                self.range_in(&local.constraints)
            }
            ExprKind::Unary(UnaryOp::Negate, operand) => {
                let (low, high) = self.whole_range(operand)?;
                Some((high.checked_neg()?, low.checked_neg()?))
            }
            ExprKind::Binary(op, left, right) => {
                let (left, right) = (self.whole_range(left)?, self.whole_range(right)?);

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

    /// The lowest and highest values `value`, a whole number, can be, when
    /// they're known: from what's known of the names in it, as for a place,
    /// or from the `Range` on the field it reads, as `crates` or
    /// `shipment.crates`.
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
            _ => None,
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
