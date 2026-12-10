//! Noting, for size hints, how long each value given to a field can be and
//! what whole numbers it can be. Nothing here changes the C written.

use croft_analysis::types::Resolved;
use croft_analysis::{Meaning, Type};
use croft_syntax::ast::{Expr, ExprKind};
use croft_syntax::Span;

use super::range::{WHOLE_HIGH, WHOLE_LOW};
use super::Writer;
use crate::size_hints::FieldSite;
use crate::value_sizes::key;

impl<'g, 'a> Writer<'g, 'a> {
    /// Notes `ty`, the type `value` was worked out as, while size hints
    /// watch, so the field it's given to knows how long it can be.
    pub(super) fn note_evaluated(&self, value: &Expr, ty: &Type) {
        if !self.gen.watching() {
            return;
        }

        let mut observed = self.gen.observed.borrow_mut();
        observed.evaluated.insert(value.id, ty.clone());

        // A native function makes its values in C, out of sight.
        if let ExprKind::Native(..) = &value.kind {
            self.gen.made_outside(ty, &mut observed.outside);
        }

        // What a port gives back comes from outside the program, so its
        // size is only known when its signature says it.
        if let ExprKind::Call(callee, _) = &value.kind {
            if let ExprKind::Field(receiver, _) = &callee.kind {
                if matches!(self.gen.facts.type_of(receiver.id), Type::Port(_)) {
                    let inside = (self.gen.inside(ty, false), self.gen.inside(ty, true));
                    observed.inputs.insert(key(value.span), inside);
                }
            }
        }
    }

    /// Notes `value`, of a field of type `ty`, given to field `field` of
    /// `owner`, or the name of the same name when there's no value, as in
    /// `Note { text }`, written at `name`.
    pub(super) fn observe_field(
        &mut self,
        owner: &Resolved,
        field: &str,
        ty: &Type,
        value: Option<&Expr>,
        name: Span,
    ) {
        if !self.gen.watching() || owner.context.starts_with("Std.") {
            return;
        }

        let held = match value {
            Some(value) => self.observed_held(value),
            None => (self.lookup(field)).and_then(|(_, ty)| self.gen.held_amount(&ty)),
        };

        let range = match (ty, value) {
            (Type::Int, Some(value)) => self.range_of(value).map(|span| (span.low, span.high)),
            _ => None,
        };

        // A range that reaches either end of a whole number isn't known.
        let range = range.filter(|(low, high)| *low > WHOLE_LOW && *high < WHOLE_HIGH);

        let site = FieldSite {
            span: value.map_or(name, |value| value.span),
            held,
            range,
            adapter: self.adapter_name(),
        };

        self.gen.observe_site(owner, field, site);
    }

    /// Notes that field `field` of `owner` was changed at `span` in a way
    /// whose size isn't known, such as adding to a list in place.
    pub(super) fn observe_unknown_field(&self, owner: &Resolved, field: &str, span: Span) {
        if !self.gen.watching() {
            return;
        }

        let site = FieldSite {
            span,
            held: None,
            range: None,
            adapter: self.adapter_name(),
        };

        self.gen.observe_site(owner, field, site);
    }

    /// How many characters, values or items `value` holds, as it was worked
    /// out, or nothing when it isn't a string, `Bytes` or collection.
    fn observed_held(&self, value: &Expr) -> Option<i64> {
        let evaluated = self.gen.observed.borrow().evaluated.get(&value.id).cloned();

        if let Some(ty) = evaluated {
            return self.gen.held_amount(&ty);
        }

        // Literals and `None` are written straight into their place.
        match &value.kind {
            ExprKind::String(text) => Some(text.len() as i64),
            ExprKind::List(items) => Some(items.len() as i64),
            _ if matches!(self.gen.facts.meaning(value.id), Some(Meaning::NoneValue)) => Some(0),
            _ => None,
        }
    }

    /// The adapter whose operation is being written, if it is one.
    fn adapter_name(&self) -> Option<String> {
        (self.own.as_ref())
            .filter(|own| own.owner.is_none())
            .map(|own| own.label.clone())
    }
}
