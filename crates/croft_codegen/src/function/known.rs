//! Places a list is known to have. A list holds at least as many items as
//! the `Length` its checks hold it to allows, or as it was made with, and a
//! place whose every value is below that, such as a loop counter's, always
//! has an item. Reading or changing one then needs no test that it's there,
//! so `list.get(i).unwrap_or(fallback)` is just the item and `list.set(i,
//! item)` just writes it, which lets the C compiler keep a small list's
//! items in registers across a loop.
//!
//! With `checks = false` a `Length` isn't checked, so a list can hold fewer
//! items than it allows. Then only how a list was made counts: a list
//! literal has as many items as it's written with, and a `let` that `set`
//! only ever gives a copy of itself with one item changed keeps as many as
//! its first value had.

use croft_analysis::symbols::SymbolKind;
use croft_analysis::{Meaning, Type};
use croft_syntax::ast::{Argument, ConstraintUse, Expr, ExprKind};

use super::{usage, Writer};
use crate::program::constraints::owner_aggregate;
use crate::types::bounds::list_item;
use crate::types::constant::evaluate;

impl<'g, 'a> Writer<'g, 'a> {
    /// The fewest items `list`, a list, holds, when that's known.
    pub(super) fn fewest_items(&self, list: &Expr) -> Option<i64> {
        match &list.kind {
            ExprKind::List(items) => Some(items.len() as i64),
            ExprKind::Name(_) if self.gen.facts.meaning(list.id) == Some(&Meaning::OwnField) => {
                None
            }
            ExprKind::Name(name) => {
                let (c, _) = self.lookup(name)?;
                self.fewest.get(&c).copied()
            }
            // `set` changes one item, so the list keeps every place it had.
            ExprKind::Call(callee, arguments) => {
                let ExprKind::Field(receiver, method) = &callee.kind else {
                    return None;
                };

                let is_method = self.gen.facts.meaning(list.id) == Some(&Meaning::Method);

                if !is_method || method.name != "set" || arguments.len() != 2 {
                    return None;
                }

                self.fewest_items(receiver)
            }
            // A field's `Length` is checked whenever a value is made with
            // it, so with checks on it holds wherever the value is read.
            ExprKind::Field(inner, field) => {
                if !self.gen.checks() || self.gen.facts.meaning(list.id) != Some(&Meaning::Property)
                {
                    return None;
                }

                let Type::Named(owner) = self.type_of(inner, None) else {
                    return None;
                };

                let fields = self.gen.model.fields(&owner);
                let (_, _, declared) = fields.iter().find(|(name, _, _)| *name == field.name)?;

                let written = (owner.context.as_str(), owner_aggregate(&owner));
                self.fewest_allowed(written, &declared.constraints)
            }
            _ => None,
        }
    }

    /// The fewest items the built-in `Length` among `constraints` allows,
    /// when it's known now. They were written in a context and maybe inside
    /// an aggregate, where their names are looked up.
    pub(super) fn fewest_allowed(
        &self,
        (context, aggregate): (&str, Option<&str>),
        constraints: &[ConstraintUse],
    ) -> Option<i64> {
        let length = constraints.iter().find(|constraint| {
            let declared = (self.gen.model)
                .resolve(context, aggregate, &constraint.name)
                .is_some_and(|found| found.kind == SymbolKind::Constraint);

            !constraint.each && !declared && constraint.name.text() == "Length"
        })?;

        let (program, model) = (self.gen.program, &self.gen.model);
        evaluate(program, model, context, length.arguments.first()?)
    }

    /// Records that the list kept in `c` holds at least `fewest` items, or
    /// forgets what was known of it when nothing is.
    pub(super) fn note_fewest(&mut self, c: &str, fewest: Option<i64>) {
        match fewest.filter(|fewest| *fewest > 0) {
            Some(fewest) => self.fewest.insert(c.to_string(), fewest),
            None => self.fewest.remove(c),
        };
    }

    /// Records the fewest items each list parameter holds, from its
    /// `Length`, which each call checks when the target has checks on.
    pub fn note_parameter_lengths(
        &mut self,
        parameters: &[(String, Type)],
        constraints: &[&[ConstraintUse]],
    ) {
        if !self.gen.checks() {
            return;
        }

        for ((name, ty), constraints) in parameters.iter().zip(constraints) {
            if list_item(ty).is_none() {
                continue;
            }

            let here = (self.context.as_str(), self.aggregate.as_deref());
            let fewest = self.fewest_allowed(here, constraints);

            if let Some((c, _)) = self.lookup(name) {
                self.note_fewest(&c, fewest);
            }
        }
    }

    /// Records the fewest items the `let` list `name` holds, just given
    /// `value`, with `constraints` written on it and `rest` the statements
    /// after it. With checks on its `Length` is checked on every value it's
    /// given. Either way, when `set` only ever changes one of its items, it
    /// keeps as many as `value` has.
    pub(super) fn note_let_fewest(
        &mut self,
        name: &str,
        value: &Expr,
        constraints: &[ConstraintUse],
        rest: &[croft_syntax::ast::Statement],
    ) {
        let Some((c, ty)) = self.lookup(name) else {
            return;
        };

        if list_item(&ty).is_none() {
            return;
        }

        let here = (self.context.as_str(), self.aggregate.as_deref());

        let checked = (self.gen.checks())
            .then(|| self.fewest_allowed(here, constraints))
            .flatten();

        let made = (usage::only_items_set(rest, name))
            .then(|| self.fewest_items(value))
            .flatten();

        self.note_fewest(&c, checked.max(made));
    }

    /// Whether `place` is always a place `list`, a list kept in `list_type`,
    /// has: every value it can be is at least zero and below both the
    /// fewest items the list holds and the most its C array holds.
    pub(super) fn has_place(&self, list: &Expr, place: &Expr, list_type: &Type) -> bool {
        let Some(item) = list_item(list_type) else {
            return false;
        };

        // A list of entities is read by identity rather than by place.
        if self.identity_field(item).is_some() {
            return false;
        }

        let (Some(range), Some(fewest)) = (self.range_of(place), self.fewest_items(list)) else {
            return false;
        };

        range.low >= 0 && range.high < fewest && range.high < self.gen.capacity(list_type)
    }

    /// `list.get(place).unwrap_or(fallback)` when `option` is the
    /// `list.get(place)` and the list always has that place: the item, with
    /// no option and no fallback. `ty` is the type `unwrap_or` gives back.
    /// The fallback is never needed, so it must be one that working out
    /// could change nothing: see `settled`.
    pub(super) fn known_item(
        &mut self,
        option: &Expr,
        arguments: &[Argument],
        ty: &Type,
    ) -> Option<String> {
        let ExprKind::Call(callee, given) = &option.kind else {
            return None;
        };

        let ExprKind::Field(list, method) = &callee.kind else {
            return None;
        };

        let ([place], [fallback]) = (given.as_slice(), arguments) else {
            return None;
        };

        let is_method = self.gen.facts.meaning(option.id) == Some(&Meaning::Method);

        if !is_method || method.name != "get" || !self.settled(&fallback.value) {
            return None;
        }

        if !matches!(self.type_of(list, None), Type::List(_)) {
            return None;
        }

        // Only a name, or a field of one, is worked out before it's known
        // whether the place is there, since neither writes any C.
        let plain = match &list.kind {
            ExprKind::Name(_) => true,
            ExprKind::Field(inner, _) => matches!(inner.kind, ExprKind::Name(_)),
            _ => false,
        };

        if !plain {
            return None;
        }

        let (c, bounded) = self.eval(list, None);

        if !self.has_place(list, &place.value, &bounded) {
            return None;
        }

        let item = list_item(&bounded)?.clone();
        let position = self.value(&place.value, &Type::Int);
        let kept = self.gen.keep_bound(&item, ty);
        let temp = self.temp(&kept);

        self.copy_into(&temp, &format!("{c}.items[{position}]"), &item, &kept);

        Some(temp)
    }

    /// Whether `value` is a fallback that, left unworked out, changes
    /// nothing a program that keeps its constraints could see: a literal, a
    /// name, a field of one, a record or a call to a function made of those.
    /// Functions have no effects, and a large fallback is already only
    /// worked out when there's no value.
    fn settled(&self, value: &Expr) -> bool {
        match &value.kind {
            ExprKind::Int(_)
            | ExprKind::Float(_)
            | ExprKind::String(_)
            | ExprKind::Bool(_)
            | ExprKind::Name(_) => true,
            ExprKind::Field(inner, _) => self.settled(inner),
            ExprKind::Unary(_, operand) => {
                matches!(operand.kind, ExprKind::Int(_) | ExprKind::Float(_))
            }
            ExprKind::Record(_, fields) => (fields.iter())
                .filter_map(|field| field.value.as_ref())
                .all(|field| self.settled(field)),
            ExprKind::Call(callee, arguments) => {
                let is_function = matches!(
                    self.gen.facts.meaning(value.id),
                    Some(Meaning::Declared(found))
                        if matches!(found.kind, SymbolKind::Function | SymbolKind::Translation)
                );

                is_function
                    && matches!(callee.kind, ExprKind::Name(_))
                    && (arguments.iter()).all(|argument| self.settled(&argument.value))
            }
            _ => false,
        }
    }
}
