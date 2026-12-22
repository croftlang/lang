//! Structs, enums and errors.

use std::collections::HashSet;

use croft_syntax::ast::{EnumDecl, Expr, ExprKind, Identifier, Path, ValueDecl};

use super::{Checker, Scope};
use crate::facts::Reference;
use crate::symbols::SymbolKind;
use crate::types::Type;

/// The most variants an enum can have: generated C keeps which one a value
/// is in a `croft_u8`.
const MOST_VARIANTS: usize = 256;

impl<'a> Checker<'a> {
    /// A value's fields and invariants. Making a value can't fail, so each
    /// invariant must hold and names no error.
    pub(super) fn check_value(&mut self, scope: &Scope<'a>, value: &ValueDecl) {
        self.check_fields(scope, &value.fields);

        let owner = self.declared_type(scope, &value.name.name);

        for invariant in &value.invariants {
            self.check_constraint_use(scope, &invariant.constraint);
            self.check_constrained_type(scope, &invariant.constraint, &owner);

            if invariant.error.is_none() {
                continue;
            }

            let message = format!(
                "making a struct can't fail, so its invariant must hold: `invariant {}`, without `or`",
                invariant.constraint.text()
            );

            self.error(message, invariant.constraint.name.span());
        }
    }

    /// The type a value declared in `scope`'s context
    /// as `name` makes, or `Unknown` for a generic value, whose invariant
    /// checks each of its instances.
    pub(super) fn declared_type(&self, scope: &Scope, name: &str) -> Type {
        let Some(found) = self.lookup(&scope.context.name.name, name) else {
            return Type::Unknown;
        };

        if self.generic_value(&found).is_some() {
            return Type::Unknown;
        }

        Type::Named(found)
    }

    /// An enum's variants are each declared once, and what it includes is an
    /// enum or an error.
    pub(super) fn check_enum(&mut self, scope: &Scope<'a>, enum_decl: &EnumDecl) {
        let mut seen = HashSet::new();

        for variant in &enum_decl.variants {
            if !seen.insert(variant.name.name.as_str()) {
                let message = format!("variant `{}` is declared more than once", variant.name.name);
                self.error(message, variant.name.span);
            }

            self.note_variant(scope, enum_decl, &variant.name);

            let owner = format!(
                "variant `{}` of `{}`",
                variant.name.name, enum_decl.name.name
            );
            self.check_field_lengths(&owner, &variant.fields);
            self.check_fields(scope, &variant.fields);

            for value in variant.fields.iter().filter_map(|f| f.value.as_ref()) {
                let message =
                    "a variant's fields have no starting values, since they are given like arguments";
                self.error(message, value.span);
            }
        }

        // An error enum's own variants are errors, and hold others as errors do.
        let is_error = (self.lookup(&scope.context.name.name, &enum_decl.name.name))
            .is_some_and(|named| self.is_error_type(&named));

        if is_error {
            for variant in &enum_decl.variants {
                let name = format!("{}.{}", enum_decl.name.name, variant.name.name);
                self.check_held_errors(scope, &name, &variant.fields);
            }
        } else {
            self.check_variant_count(scope, enum_decl);
        }

        let kinds = [SymbolKind::Enum, SymbolKind::Error];

        for include in &enum_decl.includes {
            let expected = "an enum or an error to take in";

            let Some(found) = self.expect_kind(scope, include, &kinds, expected) else {
                continue;
            };

            if self.is_error_type(&found) == enum_decl.error {
                continue;
            }

            let message = spread_across(&enum_decl.name.name, enum_decl.error, &include.text());
            self.error(message, include.span());
        }
    }

    /// An enum that isn't made of errors keeps which variant it is in one
    /// byte, so it has at most 256 variants, counting the ones it takes in.
    /// Errors keep a wider code, so an enum of errors has no such limit.
    fn check_variant_count(&mut self, scope: &Scope<'a>, enum_decl: &EnumDecl) {
        let Some(named) = self.lookup(&scope.context.name.name, &enum_decl.name.name) else {
            return;
        };

        let count = self.variants_of(&named).len();

        if count <= MOST_VARIANTS {
            return;
        }

        let name = &enum_decl.name.name;

        let counted = if count > enum_decl.variants.len() {
            format!("{count} variants with the ones it takes in")
        } else {
            format!("{count} variants")
        };

        let message = format!(
            "enum `{name}` has {counted}, but an enum can't have more than {MOST_VARIANTS}; \
             split it into smaller enums"
        );

        self.error(message, enum_decl.name.span);
    }

    /// Notes a variant's own name where its enum declares it, for editors,
    /// as naming its enum, the way a variant used elsewhere is noted.
    fn note_variant(&self, scope: &Scope, enum_decl: &EnumDecl, variant: &Identifier) {
        let Some(target) = self.lookup(&scope.context.name.name, &enum_decl.name.name) else {
            return;
        };

        self.references.borrow_mut().push(Reference {
            span: variant.span,
            name: variant.name.clone(),
            target,
        });
    }
}

/// The name an expression spells, if it is just a name: `HitWall`, `Snake.HitWall`.
pub(super) fn expr_path(value: &Expr) -> Option<Path> {
    match &value.kind {
        ExprKind::Name(name) => {
            let segment = Identifier {
                name: name.clone(),
                span: value.span,
            };

            Some(Path {
                segments: vec![segment],
            })
        }
        ExprKind::Field(inner, field) => {
            let mut path = expr_path(inner)?;
            path.segments.push(field.clone());
            Some(path)
        }
        _ => None,
    }
}

/// The error for `..{taken}` in `name` when one is an error and the other
/// isn't: an enum takes in enums, and an error takes in errors.
fn spread_across(name: &str, is_error: bool, taken: &str) -> String {
    if is_error {
        format!(
            "`{taken}` is an enum, so the error `{name}` can't take it in with `..`: an error \
             takes in other errors, so declare `{taken}` with `error` if it's one"
        )
    } else {
        format!(
            "`{taken}` is an error, so the enum `{name}` can't take it in with `..`: an enum \
             takes in other enums, so declare `{name}` with `error` if it's one"
        )
    }
}
