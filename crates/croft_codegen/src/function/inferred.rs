//! `let`s that `set` changes, kept in their inferred size: the widest value
//! any `set` gives them. A round of `settle_sizes` notes each value given,
//! and the final C keeps the `let` in the widest. A `Length` written on the
//! `let` always wins, though a `let` every value of which is proven shorter
//! is kept shorter still, and its `Length` is still checked.

use croft_analysis::Type;
use croft_syntax::ast::{ConstraintUse, Expr, ExprId, Identifier, Statement};
use croft_syntax::span::Span;

use super::{usage, Writer};
use crate::program::inference::{
    is_inferable, with_length, TooLong, TooLongPlace, Unsized, SET_FROM_ITSELF, STILL_GROWING,
};
use crate::report::InferredValue;
use crate::types::bounds::{is_bytes, is_string, list_item};
use crate::value_sizes::{key, SizeSource};

/// A `let` whose size is worked out from every value `set` gives it.
#[derive(Debug, Clone)]
pub struct TrackedLet {
    /// Its first value's id, which its size is kept by.
    key: ExprId,
    /// Where its name is declared.
    span: Span,
    /// Its first value as written, for a message suggesting a `Length`.
    first: String,
}

/// The longest first value a message suggesting a `Length` repeats.
const FIRST_SHOWN: usize = 24;

impl<'g, 'a> Writer<'g, 'a> {
    /// The type the `let` `name`, first given `value` of the checker's type
    /// `checked` and changed by `set` in `rest`, is kept in. With no
    /// `Length`, it's the widest value it's given, its inferred size. A
    /// string set from itself in a loop has no end the compiler can see,
    /// so it keeps the shared size, as does one still growing after
    /// the rounds `settle_sizes` writes. A `Length` keeps it in that size,
    /// or in less when every value is proven shorter.
    pub(super) fn set_let_type(
        &mut self,
        name: &Identifier,
        value: &Expr,
        rest: &[Statement],
        checked: &Type,
        constraints: &[ConstraintUse],
    ) -> Type {
        let declared = self
            .gen
            .parameter_type(&self.context, checked.clone(), constraints);

        let written = (self.gen.length_bound(&self.context, constraints)).is_some();

        let fallback = |reason: &str| match written {
            true => SizeSource::Written,
            false => self.gen.default_source(&declared, Some(reason)),
        };

        if !is_inferable(checked) {
            let from = match written {
                true => SizeSource::Written,
                false => self.gen.default_source(&declared, None),
            };

            self.note_source(name.span, from);
            return declared;
        }

        if usage::sets_from_itself_in_loop(rest, &name.name) {
            if !written {
                let why = format!(
                    "`{}` is set from itself in a loop, so the compiler can't work out how long \
                     it gets",
                    name.name
                );

                self.no_size(name, value, checked, why);
            }

            self.note_source(name.span, fallback(SET_FROM_ITSELF));
            return declared;
        }

        let inferred = self.gen.inferred.borrow().clone();

        if inferred.given_up_lets.contains(&value.id) {
            if !written {
                let why = format!(
                    "the compiler can't work out how long `{}` gets, since what it's given keeps \
                     growing through calls",
                    name.name
                );

                self.no_size(name, value, checked, why);
            }

            self.note_source(name.span, fallback(STILL_GROWING));
            return declared;
        }

        let text = value.text();
        let first = match text.len() <= FIRST_SHOWN {
            true => text,
            false => "...".to_string(),
        };

        self.tracked_lets.insert(
            name.name.clone(),
            TrackedLet {
                key: value.id,
                span: name.span,
                first,
            },
        );

        let Some(widest) = inferred.lets.get(&value.id) else {
            return declared;
        };

        let widest = self.gen.owned_type(widest);

        if written {
            let kept = self.gen.narrower(&widest, &declared);
            self.note_source(name.span, SizeSource::Written);

            return kept;
        }

        self.note_source(name.span, SizeSource::Inferred);

        let from = inferred
            .lets_from
            .get(&value.id)
            .cloned()
            .unwrap_or_default();
        self.note_inferred(&name.name, &widest, from);

        widest
    }

    /// Reports the `let mut` `name`, first given `value` of the checker's
    /// type `checked`, as having no size the compiler can work out, for
    /// `why`, showing the `Length` to give it.
    fn no_size(&self, name: &Identifier, value: &Expr, checked: &Type, why: String) {
        let text = value.text();
        let first = match text.len() <= FIRST_SHOWN {
            true => text,
            false => "...".to_string(),
        };

        let message = format!(
            "{why}: give it a `Length`, such as `let mut {}: {} = {first}`",
            name.name,
            with_length(&checked.to_string(), checked)
        );

        self.gen.see_unsized(Unsized {
            span: name.span,
            message,
        });
    }

    /// The type a `let` that nothing sets is kept in: `kept`, its value's
    /// own size, unless its written `Length` is less. A written `Length` is
    /// the most it holds, so the value is checked against it as it's kept;
    /// only a smaller proven size wins
    /// over a `Length`. A list keeps its items' own sizes, since only an
    /// `each Length` says what those hold.
    pub(super) fn within_written_length(
        &self,
        kept: Type,
        checked: &Type,
        constraints: &[ConstraintUse],
    ) -> Type {
        let Some(most) = self.gen.length_bound(&self.context, constraints) else {
            return kept;
        };

        if let Some(item) = list_item(&kept) {
            if self.gen.capacity(&kept) <= most {
                return kept;
            }

            return self.gen.list_type(item.clone(), most);
        }

        if !(is_string(&kept) || is_bytes(&kept)) || self.gen.bound(&kept) <= most {
            return kept;
        }

        let declared = (self.gen).parameter_type(&self.context, checked.clone(), constraints);

        self.gen.narrower(&kept, &declared)
    }

    /// Notes a `let` kept in its inferred size, `kept`, which `from` gave
    /// it, so a stack too deep for the target can name it.
    fn note_inferred(&self, name: &str, kept: &Type, from: String) {
        if self.gen.settling.get() || self.function.is_empty() {
            return;
        }

        let bytes = is_bytes(kept);
        let first = (self.tracked_lets.get(name)).map_or_else(String::new, |t| t.first.clone());

        self.gen.inferred_values.borrow_mut().push(InferredValue {
            function: self.function.clone(),
            name: name.to_string(),
            holds: self.gen.bound(kept),
            bytes: self.gen.memory_layout(kept).size,
            default: match bytes {
                true => self.gen.sizes.bytes_capacity,
                false => self.gen.sizes.string_capacity,
            },
            is_bytes: bytes,
            from,
            first,
        });
    }

    /// Notes where the size of the `let` declared at `span` comes from, for
    /// hover.
    fn note_source(&self, span: Span, from: SizeSource) {
        self.gen.let_sources.borrow_mut().insert(key(span), from);
    }

    /// The first value of the `let` `name`, of type `ty`, written while a
    /// round of `settle_sizes` notes what each `let` is given.
    pub(super) fn measured_first(&mut self, name: &str, value: &Expr, ty: &Type) -> String {
        let before = self.gen.start_asking();
        let (c, bounded) = self.eval(value, Some(ty));
        let asked = self.gen.asked_since(before);

        self.see_given(name, value, &bounded, ty, asked);
        self.convert(c, &bounded, ty)
    }

    /// Writes `name = value` while a round of `settle_sizes` notes what
    /// each `let` is given, when `name` is a `let` kept in its inferred
    /// size, and says whether it did. A value that reads the `let` itself
    /// reads it as only as wide as what it was given before, so a string
    /// set once from itself, outside a loop, grows only by what it adds.
    pub(super) fn measured_set(&mut self, name: &str, value: &Expr) -> bool {
        if !self.gen.settling.get() {
            return false;
        }

        let Some(tracked) = self.tracked_lets.get(name).cloned() else {
            return false;
        };

        let Some((target, ty)) = self.lookup(name) else {
            return false;
        };

        let earlier = (usage::uses(value, name))
            .then(|| self.gen.seen_let(tracked.key))
            .flatten();

        let kept = earlier.map(|earlier| self.retype(name, earlier));

        let before = self.gen.start_asking();
        let (c, bounded) = self.eval(value, Some(&ty));
        let asked = self.gen.asked_since(before);

        if let Some(kept) = kept {
            self.retype(name, kept);
        }

        self.see_given(name, value, &bounded, &ty, asked);

        let c = self.convert(c, &bounded, &ty);
        self.line(format!("{target} = {c};"));

        true
    }

    /// Notes `value`, of type `bounded`, given to the tracked `let` `name`
    /// of type `ty`, and whether making it asked for more than any string or
    /// `Bytes` holds, which `asked` counts.
    fn see_given(
        &mut self,
        name: &str,
        value: &Expr,
        bounded: &Type,
        ty: &Type,
        asked: (i64, i64),
    ) {
        let Some(tracked) = self.tracked_lets.get(name).cloned() else {
            return;
        };

        let given = self.gen.owned_type(&self.gen.keep_bound(bounded, ty));
        self.gen.see_let(tracked.key, &given, value.text());

        let bytes = is_bytes(&given);
        let most = if bytes { asked.1 } else { asked.0 };

        if most <= self.gen.max_length() {
            return;
        }

        self.gen.see_too_long(TooLong {
            span: tracked.span,
            place: TooLongPlace::Let {
                name: name.to_string(),
                first: tracked.first,
            },
            asked: most,
            bytes,
        });
    }

    /// Makes the name `name` read as a value of `ty`, giving back the type
    /// it read as before.
    fn retype(&mut self, name: &str, ty: Type) -> Type {
        self.forget_ranges();

        let scope = (self.scopes.iter_mut().rev()).find(|scope| scope.contains_key(name));

        let Some((c, held)) = scope.and_then(|scope| scope.get_mut(name)) else {
            return ty;
        };

        let c = c.clone();
        let before = std::mem::replace(held, ty.clone());

        self.bounded.remove(&c);
        self.typed(c, &ty);

        before
    }
}
