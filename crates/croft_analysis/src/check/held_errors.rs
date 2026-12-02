//! What an error's fields can hold: another error only directly, such as
//! `inner: Locked`, where code generation keeps it in a type with room for
//! just the errors it can be, and never the error itself, which would never end.

use std::collections::HashSet;

use croft_syntax::ast::Field;

use super::{Checker, Scope};
use crate::symbols::SymbolKind;
use crate::types::{Resolved, Type};

/// An error by its context and name, such as `Board.Lost`, or an error
/// enum's own variant, such as `DoorError.Jammed`.
type ErrorKey = (String, String);

impl<'a> Checker<'a> {
    /// Each field of the error `error` that holds another error holds it
    /// directly, and never holds `error` again.
    pub(super) fn check_held_errors(&mut self, scope: &Scope<'a>, error: &str, fields: &[Field]) {
        let own = (scope.context.name.name.clone(), error.to_string());

        for field in fields {
            let ty = self.lower_type(scope, &field.ty);
            let name = &field.name.name;

            if self.is_error_value(&ty) {
                if self.can_hold(&ty, &own, &mut HashSet::new()) {
                    let message = format!(
                        "error `{error}` can't hold itself, but its field `{name}` can; \
                         give `{name}` an error that never holds `{error}`"
                    );

                    self.error(message, field.name.span);
                }

                continue;
            }

            let Some(held) = self.error_inside(&ty, &mut HashSet::new()) else {
                continue;
            };

            let message = format!(
                "error `{error}` can only hold another error directly, but its field `{name}` \
                 keeps `{held}` inside `{ty}`; give `{error}` a field of type `{held}` instead"
            );

            self.error(message, field.name.span);
        }
    }

    /// Whether values of `ty` are errors.
    fn is_error_value(&self, ty: &Type) -> bool {
        match ty {
            Type::Errors(_) => true,
            Type::Named(named) => self.is_error_type(named),
            _ => false,
        }
    }

    /// Whether an error of type `ty` can be `own`, or hold it in a field,
    /// through any errors it holds in turn. `seen` keeps each error from
    /// being followed twice.
    fn can_hold(&self, ty: &Type, own: &ErrorKey, seen: &mut HashSet<ErrorKey>) -> bool {
        let Type::Named(named) = ty else {
            return false;
        };

        for variant in self.variants_of(named) {
            let key = match &variant.error {
                Some(error) => (error.context.clone(), error.name.clone()),
                None => (
                    variant.declared_in.context.clone(),
                    format!("{}.{}", variant.declared_in.name, variant.name),
                ),
            };

            if key == *own {
                return true;
            }

            if !seen.insert(key) {
                continue;
            }

            for field in variant.fields {
                let ty = self.lower_type(&variant.scope, &field.ty);

                if self.is_error_value(&ty) && self.can_hold(&ty, own, seen) {
                    return true;
                }
            }
        }

        false
    }

    /// The first error `ty` keeps inside it: in a list, set, option, map or
    /// result, or in a field of a value, entity, aggregate or enum it names.
    /// `seen` keeps a type that holds itself from being followed twice.
    fn error_inside(&self, ty: &Type, seen: &mut HashSet<Resolved>) -> Option<Type> {
        let inside: Vec<Type> = match ty {
            Type::List(item) | Type::SizedList(item, _) | Type::Set(item) | Type::Option(item) => {
                vec![(**item).clone()]
            }
            Type::Map(key, value) | Type::Result(key, value) => {
                vec![(**key).clone(), (**value).clone()]
            }
            Type::Named(named) if seen.insert(named.clone()) => self.field_types_of(named),
            _ => Vec::new(),
        };

        for ty in inside {
            if self.is_error_value(&ty) {
                return Some(ty);
            }

            if let Some(held) = self.error_inside(&ty, seen) {
                return Some(held);
            }
        }

        None
    }

    /// The types of the fields of a value, entity or aggregate, or of the
    /// variants of an enum.
    fn field_types_of(&self, named: &Resolved) -> Vec<Type> {
        if named.kind == SymbolKind::Enum {
            return (self.variants_of(named).into_iter())
                .flat_map(|variant| {
                    (variant.fields.iter()).map(move |field| (variant.scope, field))
                })
                .map(|(scope, field)| self.lower_type(&scope, &field.ty))
                .collect();
        }

        let scope = self.scope_of(named);

        (self.fields_of(named).unwrap_or(&[]).iter())
            .map(|field| self.lower_type(&scope, &field.ty))
            .collect()
    }
}
