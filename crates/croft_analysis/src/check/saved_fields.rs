//! What an aggregate a repository saves can hold. A save writes every
//! number as a whole number, so a `Float` would come back changed, and it
//! has no way to write a `Result`. Both are refused in the aggregate's own
//! fields and anywhere inside them: lists, sets, maps, options, values,
//! entities, enums and the errors it holds.

use std::collections::HashSet;

use super::Checker;
use crate::symbols::SymbolKind;
use crate::types::{Resolved, Type};

/// A type a save can't keep.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Unsaved {
    /// A `Float`, which a save would round to a whole number.
    Float,
    /// A `Result`, which a save has no way to write.
    Result,
}

impl<'a> Checker<'a> {
    /// Reports each field of `aggregate`, saved by `repository`, that holds
    /// a `Float` or a `Result`, at the field.
    pub(super) fn check_saved_fields(&mut self, repository: &str, aggregate: &Resolved) {
        let scope = self.scope_of(aggregate);
        let fields = self.fields_of(aggregate).unwrap_or(&[]);

        for field in fields {
            let ty = self.lower_type(&scope, &field.ty);
            let mut seen = HashSet::from([aggregate.clone()]);

            let Some((unsaved, inside)) = self.unsaved_inside(&ty, &mut seen) else {
                continue;
            };

            let name = &field.name.name;
            let saves = format!("repository `{repository}` saves `{}`", aggregate.name);

            let inside = match inside {
                Some(place) => format!(", as `{place}` does"),
                None => String::new(),
            };

            let message = match unsaved {
                Unsaved::Float => format!(
                    "{saves}, so its field `{name}` can't hold a `Float`{inside}; \
                     use a `Decimal` instead, such as `Decimal<2>`"
                ),
                Unsaved::Result => format!(
                    "{saves}, so its field `{name}` can't hold a `Result`{inside}; \
                     keep the value in an `Option` or the error in a field of its own instead"
                ),
            };

            self.error(message, field.name.span);
        }
    }

    /// The first `Float` or `Result` a value of `ty` holds, with the field
    /// of a declaration it's in, such as `Spot.y`, when it isn't `ty`
    /// itself or straight inside a list, set, map or option. `seen` keeps a
    /// declaration that holds itself from being followed twice.
    fn unsaved_inside(
        &self,
        ty: &Type,
        seen: &mut HashSet<Resolved>,
    ) -> Option<(Unsaved, Option<String>)> {
        match ty {
            Type::Float => Some((Unsaved::Float, None)),
            Type::Result(..) => Some((Unsaved::Result, None)),
            Type::List(item) | Type::SizedList(item, _) | Type::Set(item) | Type::Option(item) => {
                self.unsaved_inside(item, seen)
            }
            Type::Map(key, value) => {
                (self.unsaved_inside(key, seen)).or_else(|| self.unsaved_inside(value, seen))
            }
            Type::Errors(members) => (members.iter()).find_map(|m| self.unsaved_inside(m, seen)),
            Type::Named(named) if seen.insert(named.clone()) => {
                for (place, field_type) in self.named_fields(named) {
                    if let Some((unsaved, inside)) = self.unsaved_inside(&field_type, seen) {
                        return Some((unsaved, inside.or(Some(place))));
                    }
                }

                None
            }
            _ => None,
        }
    }

    /// The fields of a value, entity, aggregate or error, or of the
    /// variants of an enum, each with its place, such as `Spot.y` or
    /// `Shape.Circle.radius`.
    pub(super) fn named_fields(&self, named: &Resolved) -> Vec<(String, Type)> {
        if named.kind == SymbolKind::Enum {
            let mut fields = Vec::new();

            for variant in self.variants_of(named) {
                let owner = match &variant.error {
                    Some(error) => error.name.clone(),
                    None => format!("{}.{}", variant.declared_in.name, variant.name),
                };

                for field in variant.fields {
                    let place = format!("{owner}.{}", field.name.name);
                    fields.push((place, self.lower_type(&variant.scope, &field.ty)));
                }
            }

            return fields;
        }

        let scope = self.scope_of(named);

        (self.fields_of(named).unwrap_or(&[]).iter())
            .map(|field| {
                let place = format!("{}.{}", named.name, field.name.name);
                (place, self.lower_type(&scope, &field.ty))
            })
            .collect()
    }
}
