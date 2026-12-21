//! Records, `with`, and the field values they are given.

use std::collections::HashSet;

use croft_syntax::ast::{Expr, FieldValue, Path};

use super::no_field::FieldUse;
use super::BodyChecker;
use crate::check::type_arguments::Matched;
use crate::symbols::SymbolKind;
use crate::types::{Resolved, Type};

impl<'c, 'a> BodyChecker<'c, 'a> {
    /// Checks each field value against the field it names in `ty`. A field
    /// given again and again is reported once.
    pub(super) fn field_values(&mut self, ty: &Type, fields: &[FieldValue]) {
        let mut seen = HashSet::new();
        let mut given_again = HashSet::new();

        for given in fields {
            let name = &given.name;

            if !seen.insert(name.name.as_str()) && given_again.insert(name.name.as_str()) {
                self.error(
                    format!("`{}` is given more than once", name.name),
                    name.span,
                );
            }

            let field_type = match ty {
                Type::Named(named) => self.checker.field_type(named, &name.name),
                Type::Unknown => Some(Type::Unknown),
                _ => None,
            };

            let Some(field_type) = field_type else {
                let message = self.no_field(ty, &name.name, FieldUse::Change);
                self.error(message, name.span);
                continue;
            };

            let defined = self.field_span(ty, &name.name);
            let kind = crate::facts::MemberKind::Field;
            self.note_member(name, ty, &field_type, kind, defined);

            if let Type::Named(named) = ty {
                self.check_known_field(named, given);
            }

            match &given.value {
                Some(value) => {
                    self.expect(value, &field_type);
                }
                None => {
                    let found = self.name(None, &name.name, name.span, Some(&field_type));

                    if !self.checker.accepts(&field_type, &found) {
                        let message = format!(
                            "expected `{field_type}` for `{}`, found `{found}`",
                            name.name
                        );

                        self.error(message, name.span);
                    }
                }
            }
        }
    }

    /// `Position { x: 10, y: 20 }`: every field without a starting value, and
    /// each field at most once. A generic value,
    /// `Pair { first: 1, second: "a" }`, is the instance its fields, or the
    /// type expected, call for.
    pub(super) fn record(
        &mut self,
        path: &Path,
        fields: &[FieldValue],
        expected: Option<&Type>,
    ) -> Type {
        let kinds = [SymbolKind::Value, SymbolKind::Error];

        let Some(found) = self
            .checker
            .expect_kind(&self.scope, path, &kinds, "a struct or error")
        else {
            return Type::Unknown;
        };

        let found = match self.checker.generic_value(&found) {
            Some(_) => match self.generic_record(&found, path, fields, expected) {
                Some(instance) => instance,
                None => return Type::Unknown,
            },
            None => found,
        };

        let declared = self.checker.fields_of(&found).unwrap_or(&[]);

        let names: Vec<String> = (declared.iter())
            .filter(|field| field.value.is_none())
            .map(|field| field.name.name.clone())
            .collect();

        for name in &names {
            if !fields.iter().any(|given| &given.name.name == name) {
                self.error(
                    format!("`{}` needs a value for `{name}`", path.text()),
                    path.span(),
                );
            }
        }

        let ty = Type::Named(found);
        self.field_values(&ty, fields);

        ty
    }

    /// `{ ..start, x: 11 }`: a copy with some fields replaced.
    pub(super) fn with(&mut self, base: &Expr, fields: &[FieldValue]) -> Type {
        if let Some(ty) = self.with_on_a_type(base, fields) {
            return ty;
        }

        let ty = self.expr(base, None);

        self.field_values(&ty, fields);
        ty
    }

    /// `{ ..Position, x: 1 }`: a copy of a type's name rather than a value
    /// of it, when what was meant is a new one, `Position { x: 1 }`.
    fn with_on_a_type(&mut self, base: &Expr, fields: &[FieldValue]) -> Option<Type> {
        let path = self.as_type_path(base)?;
        let found = self.checker.resolve(&self.scope, &path)?;
        let made = self.how_to_make(&found)?;

        let message = format!(
            "`{{ ..{} }}` copies a `{}` you already have; make a new one with {made}",
            path.text(),
            path.text()
        );

        self.error(message, base.span);

        let ty = Type::Named(found);
        self.field_values(&ty, fields);
        Some(ty)
    }

    /// The instance a generic record makes: the one expected, or the one its
    /// field values' types call for. A mistake in working them out is
    /// reported at `path`, the template's name as written.
    fn generic_record(
        &mut self,
        template: &Resolved,
        path: &Path,
        fields: &[FieldValue],
        expected: Option<&Type>,
    ) -> Option<Resolved> {
        if let Some(Type::Named(instance)) = expected {
            if self
                .checker
                .is_instance_of(&Type::Named(instance.clone()), template)
            {
                return Some(instance.clone());
            }
        }

        let declaration = self.checker.generic_value(template)?;
        let mut bound = Matched::default();
        let template_scope = self.checker.scope_of(template);

        let mut given_unknown = false;

        for given in fields {
            let Some(value) = &given.value else { continue };
            let found = self.expr(value, None);
            given_unknown |= found.is_unknown();

            let field = declaration
                .fields
                .iter()
                .find(|f| f.name.name == given.name.name);

            if let Some(field) = field {
                let parameters = &declaration.type_parameters;
                self.checker
                    .match_type(&template_scope, &field.ty, &found, parameters, &mut bound);
            }
        }

        let arguments = self.type_arguments(
            &declaration.type_parameters,
            &bound,
            given_unknown,
            template,
            path.span(),
        )?;

        self.checker.instance(&self.scope, template, arguments).ok()
    }
}
