//! Working out a generic template's type arguments: from what it is given,
//! from an instance it is given, and written out to name an instance.

use std::collections::HashMap;

use croft_syntax::ast::{Identifier, Path, TypeExpr};

use super::{Checker, Resolved, Scope};
use crate::standard::type_name;
use crate::symbols::name_parts;
use crate::types::Type;

/// What a template's type parameters were matched with so far.
#[derive(Default)]
pub(super) struct Matched {
    /// The type each type parameter was matched with, by its name.
    pub types: HashMap<String, Type>,
    /// The type each was written as, where that's known, with the
    /// constraints its type arguments have.
    pub written: HashMap<String, TypeExpr>,
}

/// `ty` with the constraints `shape` writes on its type arguments, at any
/// depth, where the two have the same type arguments.
pub(super) fn with_constraints_of(mut ty: TypeExpr, shape: &TypeExpr) -> TypeExpr {
    if ty.arguments.len() != shape.arguments.len() {
        return ty;
    }

    ty.constraints = shape.constraints.clone();
    ty.arguments = (ty.arguments.into_iter().zip(&shape.arguments))
        .map(|(argument, shape)| with_constraints_of(argument, shape))
        .collect();

    ty
}

impl<'a> Checker<'a> {
    /// A type written out, so it can be an instance's type argument in the
    /// context that uses it, or `None` for a type that can't be written.
    pub(super) fn type_expr_of(&self, ty: &Type, context: &str) -> Option<TypeExpr> {
        let simple = |name: &str| TypeExpr::named(path_of(name));

        let generic = |name: &str, arguments: Vec<TypeExpr>| TypeExpr {
            arguments,
            ..TypeExpr::named(path_of(name))
        };

        Some(match ty {
            Type::Int => simple("Int"),
            Type::Float => simple("Float"),
            Type::Bool => simple("Bool"),
            Type::String => simple("String"),
            Type::Bytes => simple("Bytes"),
            Type::Unit => simple("Unit"),
            Type::Decimal(places) => TypeExpr {
                number: Some(i64::from(*places)),
                ..simple("Decimal")
            },
            Type::List(item) => generic("List", vec![self.type_expr_of(item, context)?]),
            Type::Set(item) => generic("Set", vec![self.type_expr_of(item, context)?]),
            Type::Option(item) => generic("Option", vec![self.type_expr_of(item, context)?]),
            Type::Map(key, value) => generic(
                "Map",
                vec![
                    self.type_expr_of(key, context)?,
                    self.type_expr_of(value, context)?,
                ],
            ),
            Type::Result(value, error) => generic(
                "Result",
                vec![
                    self.type_expr_of(value, context)?,
                    self.type_expr_of(error, context)?,
                ],
            ),
            Type::Named(named) if named.context == context => simple(&named.name),
            Type::Named(named) => simple(&format!("{}.{}", named.context, named.name)),
            _ => return None,
        })
    }

    /// Works out a template's type parameters by matching a parameter's
    /// written type against the type of what is passed.
    /// `scope` is where `written` was written, the template's own.
    pub(super) fn match_type(
        &self,
        scope: &Scope,
        written: &TypeExpr,
        found: &Type,
        parameters: &[Identifier],
        matched: &mut Matched,
    ) {
        self.match_shaped(scope, written, (found, None), parameters, matched);
    }

    /// `match_type`, with `shape`, the type `found` was written as when
    /// it's known, such as an instance's type argument: a type parameter
    /// matched with it keeps the constraints it was written with, so
    /// `Pair<A, B>` given a `Pair<Int, String & Length(0, 8)>` makes `B` a
    /// `String & Length(0, 8)`.
    fn match_shaped(
        &self,
        scope: &Scope,
        written: &TypeExpr,
        (found, shape): (&Type, Option<&TypeExpr>),
        parameters: &[Identifier],
        matched: &mut Matched,
    ) {
        let name = type_name(&written.path);

        if parameters.iter().any(|p| p.name == name) && written.arguments.is_empty() {
            if !found.is_unknown() && !matched.types.contains_key(&name) {
                matched.types.insert(name.clone(), found.clone());

                if let Some(shape) = shape {
                    matched.written.insert(name, shape.clone());
                }
            }

            return;
        }

        let inner: Vec<Type> = match (name.as_str(), found) {
            ("List", Type::List(item))
            | ("Set", Type::Set(item))
            | ("Option", Type::Option(item)) => vec![(**item).clone()],
            ("Map", Type::Map(key, value)) | ("Result", Type::Result(key, value)) => {
                vec![(**key).clone(), (**value).clone()]
            }
            (_, Type::Named(instance)) => self.instance_arguments(scope, written, instance),
            _ => return,
        };

        // What each part was written as: an instance's own type arguments,
        // or the parts of the shape `found` was written as.
        let shapes: &[TypeExpr] = match found {
            Type::Named(instance) => (self.program.instances.iter())
                .find(|r| r.context == instance.context && r.name() == instance.name)
                .map_or(&[], |request| request.arguments.as_slice()),
            _ => shape.map_or(&[], |shape| shape.arguments.as_slice()),
        };

        for (index, (written, found)) in written.arguments.iter().zip(&inner).enumerate() {
            let shape = shapes.get(index).filter(|_| shapes.len() == inner.len());
            self.match_shaped(scope, written, (found, shape), parameters, matched);
        }
    }

    /// The types an instance of a generic value was made with, in the order
    /// of its template's parameters, worked out from its fields. Empty when
    /// `written` doesn't name its template.
    fn instance_arguments(
        &self,
        scope: &Scope,
        written: &TypeExpr,
        instance: &Resolved,
    ) -> Vec<Type> {
        let Some(template) = self.resolve(scope, &written.path) else {
            return Vec::new();
        };

        let Some(declaration) = self.generic_value(&template) else {
            return Vec::new();
        };

        if !self.is_instance_of(&Type::Named(instance.clone()), &template) {
            return Vec::new();
        }

        let mut matched = Matched::default();
        let template_scope = self.scope_of(&template);

        for field in &declaration.fields {
            if let Some(found) = self.field_type(instance, &field.name.name) {
                self.match_type(
                    &template_scope,
                    &field.ty,
                    &found,
                    &declaration.type_parameters,
                    &mut matched,
                );
            }
        }

        (declaration.type_parameters.iter())
            .map(|p| matched.types.get(&p.name).cloned().unwrap_or(Type::Unknown))
            .collect()
    }
}

/// A dotted name as a path, with no place in the source.
fn path_of(name: &str) -> Path {
    Path {
        segments: name_parts(name)
            .into_iter()
            .map(|segment| Identifier {
                name: segment.to_string(),
                span: croft_syntax::Span::default(),
            })
            .collect(),
    }
}
