//! Which types are accepted where another is expected.

use super::{Checker, Resolved};
use crate::symbols::SymbolKind;
use crate::types::Type;

impl<'a> Checker<'a> {
    /// The errors a type stands for: an error is itself, `Room.Error` is every
    /// error of `Room`, and an enum is every error it includes.
    pub(super) fn error_members(&self, named: &Resolved) -> Vec<Resolved> {
        let context = &self.program.contexts[&named.context];

        match named.kind {
            SymbolKind::Error => vec![named.clone()],
            SymbolKind::ErrorSet => {
                let aggregate = named.name.trim_end_matches(".Error");

                let errors = context
                    .aggregates
                    .iter()
                    .filter(|a| a.name.name == aggregate);

                errors
                    .flat_map(|a| &a.errors)
                    .filter_map(|error| {
                        self.lookup(&named.context, &format!("{aggregate}.{}", error.name.name))
                    })
                    .collect()
            }
            SymbolKind::Enum => (self.includes_of(named).iter())
                .flat_map(|included| self.error_members(included))
                .collect(),
            _ => Vec::new(),
        }
    }

    /// Whether a named type is an error type. An aggregate's error set always
    /// is, even when the aggregate has no errors and the set is empty, and so
    /// is an enum that includes one, such as `enum WardError { include Bed.Error }`.
    pub(super) fn is_error_type(&self, named: &Resolved) -> bool {
        match named.kind {
            SymbolKind::Error | SymbolKind::ErrorSet => true,
            SymbolKind::Enum => {
                (self.includes_of(named).iter()).any(|included| self.is_error_type(included))
            }
            _ => false,
        }
    }

    /// Whether a value of type `from` can be used where `to` is expected.
    /// A plain value is also accepted where a `Result` of it is expected.
    pub(super) fn accepts(&self, to: &Type, from: &Type) -> bool {
        match (to, from) {
            (Type::Unknown, _) | (_, Type::Unknown) => true,
            (_, Type::Errors(errors)) if !errors.is_empty() => {
                errors.iter().all(|error| self.accepts(to, error))
            }
            // `Errors([])` is any error at all, which a domain's body can pass up.
            (Type::Errors(errors), from) if errors.is_empty() => match from {
                Type::Named(named) => self.is_error_type(named),
                Type::Errors(_) => true,
                _ => false,
            },
            // One of several errors takes any error one of them takes.
            (Type::Errors(errors), from) => errors.iter().any(|error| self.accepts(error, from)),
            // A whole number is a `Decimal` with nothing after the point. Inside a
            // list or option it would need every item converted, so it isn't taken there.
            (Type::Decimal(_), Type::Int) => true,
            // Which chain a `next` runs the rest of is checked where it's
            // passed on, against the function it's passed to.
            (Type::Next(_), Type::Next(_)) => true,
            (Type::Map(to_key, to_value), Type::Map(from_key, from_value)) => {
                self.accepts_inside(to_key, from_key) && self.accepts_inside(to_value, from_value)
            }
            (Type::List(to), Type::List(from))
            | (Type::Set(to), Type::Set(from))
            | (Type::Option(to), Type::Option(from)) => self.accepts_inside(to, from),
            // An included enum's value is translated only on its own, as in `Ok(low)`.
            (Type::Result(to_value, to_error), Type::Result(from_value, from_error)) => {
                self.accepts(to_value, from_value)
                    && !self.is_translated(to_value, from_value)
                    && self.accepts(to_error, from_error)
                    && !self.is_translated(to_error, from_error)
            }
            (Type::Result(to_value, _), _) if self.accepts(to_value, from) => true,
            (Type::Named(to), Type::Named(from)) => to == from || self.includes_errors(to, from),
            _ => to == from,
        }
    }

    /// Whether a value of type `from` can be used where `to` is expected
    /// inside a list, set, map or option. A value that changes on the way,
    /// such as an `Int` for a `Decimal`, isn't taken there, since every item
    /// would need changing.
    fn accepts_inside(&self, to: &Type, from: &Type) -> bool {
        self.accepts(to, from)
            && !matches!((to, from), (Type::Decimal(_), Type::Int))
            && !self.is_translated(to, from)
    }

    /// Whether a value of the enum `from` is translated to become the enum
    /// `to` that includes it. Each enum numbers its variants its own way, own
    /// variants first, so `Low.A` is 0 in `Low` and 1 in `enum Tile { include
    /// Low, X }`, and an enum of errors holds an error code instead. Errors
    /// all share one numbering, so one is never translated.
    pub(crate) fn is_translated(&self, to: &Type, from: &Type) -> bool {
        let (Type::Named(to), Type::Named(from)) = (to, from) else {
            return false;
        };

        to != from
            && to.kind == SymbolKind::Enum
            && from.kind == SymbolKind::Enum
            && !self.is_error_type(from)
    }

    /// Whether every error `from` stands for is one of the errors `to` stands for.
    /// An enum that includes `from` takes it whatever it holds, another enum
    /// is taken only when it has no variants of its own, and an aggregate
    /// with no errors has an empty error set: it never fails, so
    /// any error type can carry it.
    fn includes_errors(&self, to: &Resolved, from: &Resolved) -> bool {
        if self.includes_by_name(to, from) {
            return true;
        }

        if from.kind == SymbolKind::Enum {
            return self.takes_every_include(to, from);
        }

        let members = self.error_members(to);
        let from_members = self.error_members(from);

        if from.kind == SymbolKind::ErrorSet && from_members.is_empty() {
            return self.is_error_type(to);
        }

        !from_members.is_empty() && from_members.iter().all(|error| members.contains(error))
    }

    /// Whether `to` takes the enum `from`, which doesn't name it in an
    /// `include`. Only `from`'s own type can hold a variant of its own, so
    /// `from` mustn't have any, and `to` must take everything `from` includes.
    fn takes_every_include(&self, to: &Resolved, from: &Resolved) -> bool {
        let context = &self.program.contexts[&from.context];

        let Some(decl) = context.enums.iter().find(|e| e.name.name == from.name) else {
            return false;
        };

        if !decl.variants.is_empty() || decl.includes.is_empty() {
            return false;
        }

        let includes = self.includes_of(from);

        // One left out for going round in a circle is taken by nothing.
        includes.len() == decl.includes.len()
            && (includes.iter())
                .all(|included| to == included || self.includes_errors(to, included))
    }

    /// Whether the enum `to` names `from` in an `include`, itself or through
    /// an enum it includes.
    fn includes_by_name(&self, to: &Resolved, from: &Resolved) -> bool {
        if to.kind != SymbolKind::Enum {
            return false;
        }

        (self.includes_of(to).iter())
            .any(|included| included == from || self.includes_by_name(included, from))
    }
}
