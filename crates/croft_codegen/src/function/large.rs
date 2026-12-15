//! Copies of large values. On a target whose lengths are 32 bits, a value
//! over `MOST_ON_STACK` is kept in static storage, and a copy of one needs
//! that much room again, which nothing in the source shows. So the copies
//! the compiler can't avoid are errors at the line that asks for them, and
//! the message says how to work on the value where it is.

use croft_analysis::types::Resolved;
use croft_analysis::{Meaning, Type};
use croft_syntax::ast::{Expr, ExprKind};
use croft_syntax::Span;

use super::scope::MOST_ON_STACK;
use super::{usage, Writer};
use crate::names::c_field;
use crate::{Generator, TargetError};

impl Generator<'_> {
    /// Each copy of a value over 64 KiB the C makes, as an error at the
    /// statement that asks for it, in the order they're written in the
    /// source.
    pub(crate) fn large_copies(&self) -> Vec<TargetError> {
        let mut copies = self.large_copies.borrow().clone();

        copies.sort_by_key(|error| {
            error
                .span
                .map(|span| (span.source.0, span.line, span.column))
        });
        copies
    }

    /// Whether a value of `ty` is, or holds, a large map or set with a hash
    /// index, which must always hold a map or set, even before it's given
    /// one, so it can be emptied without clearing its whole index.
    pub(crate) fn holds_large_index(&self, ty: &Type) -> bool {
        if !self.is_large(ty) {
            return false;
        }

        match ty {
            Type::Map(..) | Type::Set(_) => self.sizes.index(ty).is_some(),
            Type::List(item) | Type::SizedList(item, _) | Type::Option(item) => {
                self.holds_large_index(item)
            }
            Type::Result(value, error) => {
                self.holds_large_index(value) || self.holds_large_index(error)
            }
            Type::Named(named) => (self.struct_fields(named).into_iter())
                .any(|(_, field, _)| self.holds_large_index(&field)),
            _ => false,
        }
    }

    /// Whether a value of `ty` takes more than `MOST_ON_STACK` on a target
    /// whose lengths are 32 bits. A borrowed string counts as the string
    /// it borrows from. Nothing is large on a target with 16-bit lengths.
    pub(crate) fn is_large(&self, ty: &Type) -> bool {
        self.sizes.long_lengths() && self.memory_size(&self.owned_type(ty)) > MOST_ON_STACK
    }
}

impl Writer<'_, '_> {
    /// Notes that the line being written copies `source`, a value of
    /// `from`, into a place of `to`. When both are large, that's an error
    /// at the statement being written.
    pub(crate) fn note_copy(&self, source: &str, from: &Type, to: &Type) {
        if self.gen.settling.get() || !self.gen.is_large(from) || !self.gen.is_large(to) {
            return;
        }

        let Some(span) = self.at else {
            return;
        };

        let bytes = self.gen.memory_size(&self.gen.owned_type(from));
        let target = &self.gen.target;

        let what = (self.copy_what.clone())
            .or_else(|| self.name_of(source).map(|name| format!("`{name}`")))
            .unwrap_or_else(|| describe(from));

        let advice = (self.copy_advice.clone()).unwrap_or_else(|| {
            "Work on the value where it's kept with `set`, or give it a smaller `Length`"
                .to_string()
        });

        let message = format!(
            "this copies {what}, which takes {bytes} bytes. Target `{target}` doesn't copy a \
             value over 64 KiB, since a copy needs as much room again. {advice}"
        );

        self.note_large_copy(span, message);
    }

    /// Records `message` as an error at `span`, unless that statement has
    /// one already: one copy it makes is enough to say what to change.
    fn note_large_copy(&self, span: Span, message: String) {
        let mut copies = self.gen.large_copies.borrow_mut();

        if copies.iter().any(|error| error.span == Some(span)) {
            return;
        }

        copies.push(TargetError {
            message,
            span: Some(span),
        });
    }

    /// Writes what `write` does, with `advice` as what an error about a copy
    /// it makes says to do instead, and `what`, when given, as how it names
    /// what's copied.
    pub(crate) fn advising<T>(
        &mut self,
        what: Option<String>,
        advice: String,
        write: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let outer = (
            std::mem::replace(&mut self.copy_what, what),
            self.copy_advice.replace(advice),
        );

        let written = write(self);

        (self.copy_what, self.copy_advice) = outer;
        written
    }

    /// Whether the `let` `name` can share the place `c` its value `value`
    /// was read from, rather than copy it: a large value that's just
    /// another `let` or a parameter, which nothing sets while `name` is in
    /// scope, and which isn't set itself.
    pub(crate) fn shares_place(&self, value: &Expr, c: &str, ty: &Type) -> bool {
        let ExprKind::Name(read) = &value.kind else {
            return false;
        };

        if self.gen.settling.get() || !self.gen.is_large(ty) {
            return false;
        }

        let Some((bound, _)) = self.lookup(read) else {
            return false;
        };

        bound == c && !self.changing.iter().any(|names| names.contains(read))
    }

    /// The Croft name that `c`, a C expression, reads, when it's a name in
    /// scope or a field of one: `twice` for `t_3`, `doc.text` for
    /// `(*p_doc).text`.
    pub(crate) fn name_of(&self, c: &str) -> Option<String> {
        let c = (c
            .strip_prefix("CROFT_VIEW(")
            .and_then(|c| c.strip_suffix(')')))
        .unwrap_or(c);

        let mut best: Option<(usize, String)> = None;

        for scope in &self.scopes {
            for (name, (bound, _)) in scope {
                if bound == c {
                    return Some(name.clone());
                }

                let Some(rest) = c.strip_prefix(bound.as_str()) else {
                    continue;
                };

                let is_field = rest.starts_with('.')
                    && (rest[1..].chars())
                        .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '.');

                if is_field
                    && best
                        .as_ref()
                        .is_none_or(|(length, _)| bound.len() > *length)
                {
                    let fields = rest.trim_start_matches('.').replace("X_", "");
                    best = Some((bound.len(), format!("{name}.{fields}")));
                }
            }
        }

        best.map(|(_, name)| name)
    }

    /// Notes the copies `Generator::field_copies` makes of the fields of
    /// `base`, a record of `named`, apart from those in `skip`.
    pub(crate) fn note_field_copies(&self, base: &str, named: &Resolved, skip: &[String]) {
        for (field, field_type, _) in self.gen.struct_fields(named) {
            if skip.contains(&field) {
                continue;
            }

            let kept = self.gen.own_size(named, &field).unwrap_or(field_type);
            let place = format!("{base}.{}", c_field(&field));
            self.note_copy(&place, &kept, &kept);
        }
    }

    /// When `value`, given to `name` by `set`, calls a function that reads
    /// `name` while it makes its result, how an error about the copy over
    /// `name` names it, and what to do instead.
    pub(crate) fn made_apart(&self, name: &str, value: &Expr) -> Option<(String, String)> {
        if !usage::uses(value, name) {
            return None;
        }

        let found = match (&value.kind, self.gen.facts.meaning(value.id)) {
            (ExprKind::Call(..), Some(Meaning::Declared(found))) => found,
            // Anything else made from the `let`, such as `xs.filter(...)`.
            _ => {
                return Some((
                    format!("the new value over `{name}`"),
                    format!(
                        "It's made from `{name}`, so it's made apart and then copied. Keep it \
                         in a new `let`, or give `{name}` a smaller `Length`"
                    ),
                ))
            }
        };

        let function = &found.name;
        let function = function
            .rsplit_once('.')
            .map_or(function.as_str(), |(_, op)| op);

        Some((
            format!("the result of `{function}` over `{name}`"),
            format!(
                "`{function}` reads `{name}` while it makes its result, so the result is made \
                 apart and then copied. Keep the result in a new `let`, or give `{name}` a \
                 smaller `Length`"
            ),
        ))
    }

    /// Where `list.name(...)`, a large list of `ty` made from the items of
    /// `list`, can be made: straight in `into`, when that has its C type
    /// and can't be `list` itself or share its place. A parameter may share
    /// its place with the function's own result, which a caller may give as
    /// both.
    pub(crate) fn made_list_into(
        &mut self,
        list: &str,
        name: &str,
        ty: &Type,
        into: super::Into<'_>,
    ) -> Option<String> {
        let makes_list = matches!(
            name,
            "remove" | "filter" | "map" | "reverse" | "drop" | "take" | "unique"
        );

        let (target, wanted) = into?;

        if !makes_list || !self.gen.is_large(ty) || self.gen.c_type(wanted) != self.gen.c_type(ty) {
            return None;
        }

        if super::arguments::reads_from(list, target) {
            return None;
        }

        let root = list.trim_start_matches("(*");
        let is_parameter = root.starts_with("p_") || root.starts_with("out");

        if is_parameter && target.starts_with("(*out)") {
            return None;
        }

        Some(self.place_for(ty, into))
    }
}

/// How a message names a value of `ty` that has no name: "a string".
fn describe(ty: &Type) -> String {
    match ty {
        Type::String | Type::Text(_) | Type::Borrowed(_) => "a string".to_string(),
        Type::Bytes | Type::SizedBytes(_) => "a `Bytes`".to_string(),
        Type::List(_) | Type::SizedList(..) => "a list".to_string(),
        Type::Map(..) => "a map".to_string(),
        Type::Set(_) => "a set".to_string(),
        Type::Option(_) => "an option".to_string(),
        Type::Result(..) => "a result".to_string(),
        Type::Named(named) => format!("a `{}`", named.name),
        _ => "a value".to_string(),
    }
}
