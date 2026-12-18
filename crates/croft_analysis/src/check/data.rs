//! Values, entities, enums and identities.

use std::collections::HashSet;

use croft_syntax::ast::{
    EnumDecl, Expr, ExprKind, Identifier, IdentityDecl, Invariant, Path, ValueDecl,
};
use croft_syntax::Span;

use super::constraints::ConstraintPlace;
use super::{Checker, Resolved, Scope};
use crate::facts::{BuiltinName, Reference};
use crate::program::{identifies, Context};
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
                "making a value can't fail, so its invariant must hold: `invariant {}`, without `or`",
                invariant.constraint.text()
            );

            self.error(message, invariant.constraint.name.span());
        }
    }

    /// An entity's fields and invariants. Its identity is checked with its
    /// aggregate's.
    pub(super) fn check_entity(&mut self, scope: &Scope<'a>, entity: &ValueDecl) {
        self.check_fields(scope, &entity.fields);

        let aggregate = scope.aggregate.unwrap_or_default();
        let owner = self.declared_type(scope, &format!("{aggregate}.{}", entity.name.name));

        for invariant in &entity.invariants {
            self.check_invariant(scope, invariant, &owner);
        }
    }

    /// The type a value, entity or aggregate declared in `scope`'s context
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

    /// `invariant ExitClear or ExitBlocked`: a constraint on `owner`, the
    /// entity or aggregate it is declared in, and the error it fails with.
    pub(super) fn check_invariant(&mut self, scope: &Scope, invariant: &Invariant, owner: &Type) {
        self.check_constraint_use(scope, &invariant.constraint);
        self.check_constrained_type(scope, &invariant.constraint, owner);

        let Some(error) = &invariant.error else {
            let message = "an invariant needs the error it fails with: `invariant Name or Error`";
            self.error(message, invariant.constraint.name.span());
            return;
        };

        match expr_path(error) {
            Some(path) => {
                let found = self.expect_kind(scope, &path, &[SymbolKind::Error], "an error");

                if let Some(found) = found {
                    self.check_invariant_error_is_own(scope, &found, error.span);
                }
            }
            None => self.error("expected the name of an error", error.span),
        }
    }

    /// An aggregate's commands and factories fail only with its own errors,
    /// so an invariant of the aggregate or one of its entities has to name
    /// one of them: `Board.Error` is all they can pass up.
    fn check_invariant_error_is_own(&mut self, scope: &Scope, error: &Resolved, span: Span) {
        let Some(aggregate) = scope.aggregate else {
            return;
        };

        let context = &scope.context.name.name;

        let Some(own) = self.lookup(context, &format!("{aggregate}.Error")) else {
            return;
        };

        let (own, error) = (Type::Named(own), Type::Named(error.clone()));

        if self.accepts(&own, &error) {
            return;
        }

        let message = format!(
            "`{own}` doesn't include `{error}`, so this invariant can't fail with it: declare the \
             error in `{aggregate}`"
        );

        self.error(message, span);
    }

    /// An enum's variants are each declared once, and what it includes is an
    /// enum, an error or an error set.
    pub(super) fn check_enum(&mut self, scope: &Scope<'a>, enum_decl: &EnumDecl) {
        let mut seen = HashSet::new();

        for variant in &enum_decl.variants {
            if !seen.insert(variant.name.name.as_str()) {
                let message = format!("variant `{}` is declared more than once", variant.name.name);
                self.error(message, variant.name.span);
            }

            self.note_variant(scope, enum_decl, &variant.name);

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

        let kinds = [SymbolKind::Enum, SymbolKind::Error, SymbolKind::ErrorSet];

        for include in &enum_decl.includes {
            self.expect_kind(scope, include, &kinds, "an enum or errors to include");
        }
    }

    /// An enum that isn't made of errors keeps which variant it is in one
    /// byte, so it has at most 256 variants, counting the ones it includes.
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
            format!("{count} variants with the ones it includes")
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

    /// An identity is a distinct type built on `Int` or `String`.
    pub(super) fn check_identity(&mut self, scope: &Scope, identity: &IdentityDecl) {
        let base = identity.ty.path.text();

        if base == "Int" || base == "String" {
            // Noted for editors, as a built-in type written anywhere else is.
            self.facts.builtins.push(BuiltinName {
                span: identity.ty.path.span(),
                name: base,
                from: None,
            });
        } else {
            let message = format!(
                "identity `{}` must be an `Int` or a `String`",
                identity.name.name
            );

            self.error(message, identity.ty.path.span());
        }

        let place = ConstraintPlace::Identity;
        self.check_constraints(scope, &identity.constraints, Some(&identity.ty), place);

        let ty = self.lower_type(scope, &identity.ty);

        for constraint in &identity.constraints {
            self.check_constrained_type(scope, constraint, &ty);
        }
        self.check_identity_owner(scope, identity);
    }

    /// `for` names one aggregate or entity in the identity's own context, and
    /// no other identity is for it too.
    fn check_identity_owner(&mut self, scope: &Scope, identity: &IdentityDecl) {
        let context = scope.context;
        let written = identity.owner.text();
        let span = identity.owner.span();
        let owners = owners_named(context, &identity.owner);

        match owners.as_slice() {
            [] => {
                let is_value = context.values.iter().any(|v| v.name.name == written);

                let message = if is_value {
                    format!("`{written}` is a value, which has no identity; make it an entity")
                } else {
                    format!(
                        "identity `{}` is for `{written}`, but `{}` has no aggregate or entity \
                         by that name",
                        identity.name.name, context.name.name
                    )
                };

                self.error(message, span);
            }
            [found] => {
                self.note_identity_owner(scope, &identity.owner, found);

                let first = context
                    .identities
                    .iter()
                    .find(|other| owners_named(context, &other.owner).contains(found));

                if let Some(first) = first.filter(|first| first.name.name != identity.name.name) {
                    let message = format!(
                        "`{found}` is already identified by `{}`; it has only one identity",
                        first.name.name
                    );

                    self.error(message, span);
                }
            }
            _ => {
                let message = format!(
                    "`{written}` could be {}; write which one, such as `{}`",
                    owners.join(" or "),
                    owners[0]
                );

                self.error(message, span);
            }
        }
    }

    /// Notes what `for` names in an identity, for editors: the aggregate or
    /// entity, `found` as its context names it, and in `Room.Enemy` the
    /// aggregate in front.
    fn note_identity_owner(&self, scope: &Scope, owner: &Path, found: &str) {
        let context = &scope.context.name.name;
        let mut references = self.references.borrow_mut();

        if let [outer, _] = owner.segments.as_slice() {
            if let Some(target) = self.lookup(context, &outer.name) {
                references.push(Reference {
                    span: outer.span,
                    name: outer.name.clone(),
                    target,
                });
            }
        }

        let last = owner.last();

        let Some(target) = self.lookup(context, found) else {
            return;
        };

        references.push(Reference {
            span: last.span,
            name: last.name.clone(),
            target,
        });
    }
}

/// The aggregates and entities an identity's `for` could mean, written in
/// full: `Room`, `Room.Enemy`.
fn owners_named(context: &Context, owner: &Path) -> Vec<String> {
    let mut owners = Vec::new();

    for aggregate in &context.aggregates {
        let name = aggregate.name.name.as_str();

        if identifies(owner, name, None) {
            owners.push(name.to_string());
        }

        for entity in &aggregate.entities {
            if identifies(owner, name, Some(&entity.name.name)) {
                owners.push(format!("{name}.{}", entity.name.name));
            }
        }
    }

    owners
}

/// The name an expression spells, if it is just a name: `ExitBlocked`, `Room.NotFound`.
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
