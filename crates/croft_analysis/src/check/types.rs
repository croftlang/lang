//! Types, fields, parameters and the constraints in `where` clauses.

use std::collections::HashSet;

use croft_syntax::ast::{Field, Parameter, TypeExpr};
use croft_syntax::Span;

use super::body::{BodyChecker, BodyKind};
use super::constraints::ConstraintPlace;
use super::export::imported_standard;
use super::{Checker, Scope};
use crate::facts::BuiltinName;
use crate::program::Context;
use crate::standard::{standard_context_of, type_name, wrong_standard_type_message};
use crate::symbols::SymbolKind;
use crate::types::{Type, MAX_PLACES};

/// The built-in types, each with how many type arguments it takes.
const BUILTIN_TYPES: [(&str, usize); 13] = [
    ("Int", 0),
    ("Float", 0),
    ("Decimal", 0),
    ("Bool", 0),
    ("String", 0),
    ("Bytes", 0),
    ("Unit", 0),
    ("List", 1),
    ("Map", 2),
    ("Set", 1),
    ("Option", 1),
    ("Result", 2),
    ("Next", 0),
];

impl<'a> Checker<'a> {
    /// A `Next` names the named signature that ends its chain, as
    /// `Next<Handler>`, which runs as no chain itself.
    fn check_next_end(&mut self, scope: &Scope<'a>, ty: &TypeExpr, span: Span) {
        let Some(end) = ty.arguments.first() else {
            let message =
                "`Next` names the named signature that ends its chain, as `Next<Handler>`";
            self.error(message, span);
            return;
        };

        let written = end.text();
        let span = end.path.span();

        let lowered = self.lower_type(scope, end);

        // A type that can't be found is reported as it's lowered.
        if lowered.is_unknown() {
            return;
        }

        let Type::Signature(signature) = lowered else {
            let message = format!(
                "`Next` names the named signature that ends its chain, and `{written}` isn't a named signature"
            );
            self.error(message, span);
            return;
        };

        let (parameters, _) = self.signature_parts(&signature);

        if matches!(parameters.last(), Some((_, Type::Next(_)))) {
            let message = format!(
                "`{written}` takes a `Next` of its own, so it runs as a chain and can't end one"
            );
            self.error(message, span);
        }
    }
}

/// Whether a parameter's type is `Next`.
pub(super) fn is_next(parameter: &Parameter) -> bool {
    (parameter.types.first()).is_some_and(|ty| ty.path.text() == "Next")
}

/// Whether `name` is a built-in type.
pub(super) fn is_builtin_type(name: &str) -> bool {
    BUILTIN_TYPES.iter().any(|(builtin, _)| *builtin == name)
}

/// Whether `ty` is one of an instance's type arguments, or a type argument
/// inside one, as its caller wrote it and from where. A type its template
/// writes itself, even one that reads the same, is placed in the template.
/// The constraints a type argument has don't count, as a field of type `T`
/// keeps them beside the type.
fn is_type_argument(arguments: &[TypeExpr], ty: &TypeExpr) -> bool {
    (arguments.iter())
        .any(|argument| placed_alike(argument, ty) || is_type_argument(&argument.arguments, ty))
}

/// Whether two written types name the same types, written at the same
/// places, whatever constraints they have.
fn placed_alike(one: &TypeExpr, other: &TypeExpr) -> bool {
    one.path == other.path
        && one.number == other.number
        && one.arguments.len() == other.arguments.len()
        && (one.arguments.iter().zip(&other.arguments)).all(|(one, other)| placed_alike(one, other))
}

/// A single capital letter, such as the `T` in `List<T>`, in a constraint parameter.
fn is_type_parameter(name: &str) -> bool {
    name.len() == 1 && name.starts_with(|c: char| c.is_ascii_uppercase())
}

impl<'a> Checker<'a> {
    /// A written type names a type, with as many type arguments as it takes.
    /// With `generic`, a type parameter such as `T` is a type too.
    pub(super) fn check_type(&mut self, scope: &Scope<'a>, ty: &TypeExpr, generic: bool) {
        self.check_type_reading(scope, ty, generic, false);
    }

    /// `check_type`, for a type written in a body when `in_body`, such as
    /// on a `let`: its type arguments' constraints can read the body's
    /// names, so the body checks their arguments instead.
    pub(super) fn check_type_reading(
        &mut self,
        scope: &Scope<'a>,
        ty: &TypeExpr,
        generic: bool,
        in_body: bool,
    ) {
        for (index, argument) in ty.arguments.iter().enumerate() {
            self.check_type_reading(scope, argument, generic, in_body);

            // An error is checked where it's made, by its own fields.
            if index == 1 && ty.path.text() == "Result" {
                if let Some(constraint) = argument.constraints.first() {
                    let message = format!(
                        "a `Result`'s error type can't take a constraint, since each error is \
                         checked by its own fields where it's made: take `& {}` off `{}`",
                        constraint.text(),
                        argument.path.text()
                    );

                    self.error(message, constraint.name.span());
                    continue;
                }
            }

            self.check_argument_constraint(scope, argument, in_body);
        }

        let name = type_name(&ty.path);
        let written = ty.path.text();
        let span = ty.path.span();
        let found = ty.arguments.len();

        if !ty.arguments.is_empty() {
            let lowered = self.lower_type(scope, ty);
            self.check_compared_parts(&lowered, span);
        }

        // A type argument an instance was made for was written by its
        // caller, who imported what it needed, so the template's context
        // doesn't have to. Nor does a type written in full, such as
        // `std.collections.Map`.
        let imported = is_type_argument(scope.arguments, ty) || written != name;

        if (name == "Map" || name == "Set" || name == "Decimal") && !imported {
            self.check_standard_type(scope.context, &name, span);
        }

        if name == "Decimal" {
            self.check_places(ty, &written);
        } else if ty.number.is_some() {
            self.error(format!("`{written}` takes no number"), span);
        }

        if name == "Next" && !self.next_allowed {
            let message = "`Next` can only be the last parameter of a function or a named \
                           signature, where it runs the rest of a chain";
            self.error(message, span);
        }

        if let Some((_, expected)) = BUILTIN_TYPES.iter().find(|(builtin, _)| *builtin == name) {
            // `std.collections.Map` is noted at `Map`, from its context,
            // and `std.collections` as the context.
            let from = (written != name)
                .then(|| standard_context_of(&name))
                .flatten();
            self.note_context(scope, &ty.path);

            self.facts.builtins.push(BuiltinName {
                span: ty.path.last().span,
                name: name.clone(),
                from,
            });

            if name == "Next" && found <= 1 {
                self.check_next_end(scope, ty, span);
                return;
            }

            if *expected != found {
                let expected = crate::naming::counted(expected, "type argument");
                let message = format!("`{written}` takes {expected}, found {found}");
                self.error(message, span);
                return;
            }

            if name == "Result" {
                self.check_result_error(scope, &ty.arguments[1], generic);
            }

            return;
        }

        if generic && is_type_parameter(&name) {
            return;
        }

        // A type that isn't there is reported once, whatever it's given.
        let Some(resolved) = self.resolve(scope, &ty.path) else {
            let message = (self.wrong_context_message(&name))
                .or_else(|| wrong_standard_type_message(&name, |c| self.exported_types(c)))
                .unwrap_or_else(|| crate::standard::not_found_message("a type", &name));

            self.error(message, span);
            return;
        };

        if !resolved.kind.is_type() {
            let actual = resolved.kind.describe();
            self.error(format!("expected a type, but `{name}` is {actual}"), span);
            return;
        }

        match self.generic_value(&resolved) {
            Some(template) if found != template.type_parameters.len() => {
                let parameters: Vec<&str> = (template.type_parameters.iter())
                    .map(|p| p.name.as_str())
                    .collect();

                let message = format!(
                    "`{name}` takes {}, for `{name}<{}>`, found {found}",
                    crate::naming::counted(parameters.len(), "type argument"),
                    parameters.join(", ")
                );

                self.error(message, span);
            }
            None if found > 0 => self.error(format!("`{name}` takes no type arguments"), span),
            _ => {}
        }
    }

    /// A built-in type from a standard context, such as `Map`, needs its
    /// import when it's written without its context in front.
    fn check_standard_type(&mut self, context: &Context, name: &str, span: Span) {
        let Some(standard) = standard_context_of(name) else {
            return;
        };

        if imported_standard(context, name).is_some() {
            return;
        }

        let message = format!("`{name}` needs `import {{ {name} }} from {standard}`");
        self.error(message, span);
    }

    /// The types `context` exports, in the order it exports them, such as
    /// `Date` and `Time` for `std.time`.
    fn exported_types(&self, context: &str) -> Vec<String> {
        let Some(found) = self.program.contexts.get(context) else {
            return Vec::new();
        };

        (found.exports.iter())
            .map(|path| path.text())
            .filter(|name| (self.lookup(context, name)).is_some_and(|r| r.kind.is_type()))
            .collect()
    }

    /// The error side of a written `Result` is an error type, declared with
    /// `error`, such as `error Overbooked { requested: Int }`. A type parameter, and a
    /// name that doesn't resolve, which was already reported, are left alone.
    /// So is a type argument an instance worked out for itself, which has no
    /// place in the source: the type it was worked out from is checked where
    /// it's written.
    fn check_result_error(&mut self, scope: &Scope, error: &TypeExpr, generic: bool) {
        let name = error.path.text();
        let span = error.path.span();

        if generic && is_type_parameter(&name) && error.arguments.is_empty() {
            return;
        }

        if span.line == 0 {
            return;
        }

        let lowered = self.lower_type(scope, error);

        let is_error = match &lowered {
            Type::Named(named) => self.is_error_type(named),
            Type::Unknown | Type::Errors(_) => true,
            _ => false,
        };

        if is_error {
            return;
        }

        let message = not_an_error(&error.text(), &lowered);

        self.error(message, span);
    }

    /// `Decimal<2>`: the places must be given, from 1 to `MAX_PLACES`. The
    /// errors quote it as `written`, `Decimal` or `std.numbers.Decimal`.
    fn check_places(&mut self, ty: &TypeExpr, written: &str) {
        let span = ty.path.span();

        match ty.number {
            None => self.error(
                format!("`{written}` needs its decimal places, as in `{written}<2>`"),
                span,
            ),
            Some(places) if !(1..=MAX_PLACES).contains(&places) => self.error(
                format!("`{written}` has 1 to {MAX_PLACES} decimal places, found {places}"),
                span,
            ),
            Some(_) => {}
        }
    }

    /// A type argument's own constraints, `Length(0, 8)` in `List<String &
    /// Length(0, 8)>`, each name a constraint, take the right arguments and
    /// check values of the argument's type. Their arguments read only
    /// constants, as a field's do, unless the type is written `in_body`.
    pub(super) fn check_argument_constraint(
        &mut self,
        scope: &Scope<'a>,
        argument: &TypeExpr,
        in_body: bool,
    ) {
        for constraint in &argument.constraints {
            self.check_constraint_use(scope, constraint);

            if let Some(error) = &constraint.error {
                let message = format!(
                    "only a parameter's list can fail with `or {}` when an item breaks `{}`, \
                     since a call is what fails",
                    error.text(),
                    constraint.text()
                );

                self.error(message, error.span);
            }

            if in_body {
                continue;
            }

            let ty = self.lower_type(scope, argument);
            let mut body = BodyChecker::new(self, *scope, BodyKind::Constant, ty.clone());
            body.check_arguments_of(constraint, &ty);
        }
    }

    /// Each field is declared once, and its type and constraints are checked.
    /// A field's constraints read only constants. Starting values are
    /// checked with the bodies.
    pub(super) fn check_fields(&mut self, scope: &Scope<'a>, fields: &[Field]) {
        let mut seen = HashSet::new();

        for field in fields {
            if !seen.insert(field.name.name.as_str()) {
                let message = format!("field `{}` is declared more than once", field.name.name);
                self.error(message, field.name.span);
            }

            self.check_type(scope, &field.ty, false);
            let place = ConstraintPlace::Field;
            self.check_constraints(scope, &field.constraints, Some(&field.ty), place);

            let ty = self.lower_type(scope, &field.ty);
            let mut body = BodyChecker::new(self, *scope, BodyKind::Constant, ty.clone());

            for constraint in &field.constraints {
                body.check_arguments_of(constraint, &ty);
            }
        }
    }

    /// Each parameter is declared once, with a type, and constraints that fit `place`.
    pub(super) fn check_parameters(
        &mut self,
        scope: &Scope<'a>,
        parameters: &[Parameter],
        generic: bool,
        place: ConstraintPlace,
    ) {
        self.check_parameters_taking_next(scope, parameters, generic, place, false);
    }

    /// Checks parameters as `check_parameters` does. With `takes_next`, the
    /// last can be a `Next`, as a function's or named signature's can, with
    /// no constraints, since it runs the rest of a chain.
    pub(super) fn check_parameters_taking_next(
        &mut self,
        scope: &Scope<'a>,
        parameters: &[Parameter],
        generic: bool,
        place: ConstraintPlace,
        takes_next: bool,
    ) {
        let mut seen = HashSet::new();

        for (index, parameter) in parameters.iter().enumerate() {
            let last = index + 1 == parameters.len();
            self.next_allowed = takes_next && last;

            if self.next_allowed && is_next(parameter) && !parameter.constraints.is_empty() {
                let message = format!(
                    "`{}` is a `Next`, which takes no constraints",
                    parameter.name.name
                );
                self.error(message, parameter.name.span);
            }

            let name = &parameter.name;

            if !seen.insert(name.name.as_str()) {
                self.error(
                    format!("parameter `{}` is declared more than once", name.name),
                    name.span,
                );
            }

            if parameter.types.is_empty() {
                self.error(format!("parameter `{}` needs a type", name.name), name.span);
            }

            for ty in &parameter.types {
                self.check_type(scope, ty, generic);
            }

            self.next_allowed = false;

            self.check_constraints(
                scope,
                &parameter.constraints,
                parameter.types.first(),
                place,
            );
        }
    }
}

/// The error for `written`, of type `ty`, written as the error side of a
/// `Result` when it isn't an error. A struct or an enum is declared with
/// `error` instead.
fn not_an_error(written: &str, ty: &Type) -> String {
    let kind = match ty {
        Type::Named(named) if named.kind == SymbolKind::Value => Some("a struct"),
        Type::Named(named) if named.kind == SymbolKind::Enum => Some("an enum"),
        _ => None,
    };

    match kind {
        Some(kind) => format!(
            "`{written}` is {kind}, so it can't be the error side of a `Result`: declare it \
             with `error` instead, as in `error {written} {{ ... }}`"
        ),
        None => format!(
            "`{written}` isn't an error, so it can't be the error side of a `Result`: declare \
             one with `error`, as in `error Failed {{ reason: String & Length(0, 32) }}`"
        ),
    }
}
