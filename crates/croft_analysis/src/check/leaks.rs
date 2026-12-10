//! What an exported declaration lets another context hold. An aggregate
//! stays inside its own context, so nothing a context exports can name one,
//! or anything inside one but its events, in its fields or its signature.
//! Its repository stays there too: other contexts call a service instead.

use std::collections::HashSet;

use croft_syntax::ast::{Field, FunctionDecl, Parameter, Path, TypeExpr};

use super::types::is_builtin_type;
use super::{Checker, Context, Resolved, Scope};
use crate::standard::type_name;
use crate::symbols::SymbolKind;

/// A type written in an exported declaration, and where it's written.
struct Place<'t> {
    /// Where the type is written, for messages: "parameter `room`".
    name: String,
    /// Where the type's names are looked up.
    scope: Scope<'t>,
    ty: &'t TypeExpr,
}

/// An aggregate, or a part of one, that a type holds.
struct Leak {
    /// The full name of what the type holds: `Room`, or `Room.Error`.
    name: String,
    /// The aggregate it is, or belongs to.
    aggregate: String,
    /// The context's own type that holds it, when the type doesn't name it
    /// itself.
    through: Option<String>,
}

impl<'a> Checker<'a> {
    /// Reports `path`, exported from `context`, when it is a repository, or
    /// when its fields or signature hold an aggregate of `context` or a part
    /// of one, so that another context could hold that aggregate.
    pub(super) fn check_export_leaks(&mut self, context: &'a Context, path: &Path) {
        let text = path.text();

        let Some(found) = self.lookup(&context.name.name, &text) else {
            return;
        };

        if let Some(aggregate) = self.kept_aggregate(&found) {
            let message = format!(
                "can't export `{text}`: {}; export a service that uses it instead",
                repository_reason(&aggregate)
            );

            self.error(message, path.span());
            return;
        }

        for place in self.places_of(context, &found) {
            let Some(leak) = self.leak_in(&place.scope, place.ty, &mut HashSet::new()) else {
                continue;
            };

            let message = format!(
                "can't export `{text}`: {}; an aggregate stays inside its own context, so use {} instead, and for its errors export an enum that does `include {}.Error`",
                held(&place.name, &leak),
                self.identity_phrase(&context.name.name, &leak.aggregate),
                leak.aggregate,
            );

            self.error(message, path.span());
            return;
        }
    }

    /// The aggregate `found` keeps, when it is a repository.
    pub(super) fn kept_aggregate(&self, found: &Resolved) -> Option<String> {
        if found.kind != SymbolKind::Repository {
            return None;
        }

        let context = self.program.contexts.get(&found.context)?;
        let repository = (context.repositories.iter()).find(|r| r.name.name == found.name)?;

        Some(repository.aggregate.text())
    }

    /// Every type written in the fields or signature of `found`, a
    /// declaration of `context`.
    fn places_of(&self, context: &'a Context, found: &Resolved) -> Vec<Place<'a>> {
        let scope = Scope {
            context,
            aggregate: None,
            service: None,
            arguments: &[],
            instance: None,
        };

        match found.kind {
            SymbolKind::Value | SymbolKind::Error | SymbolKind::Event => {
                let fields = self.fields_of(found).unwrap_or(&[]);
                field_places(self.scope_of(found), fields, "")
            }
            SymbolKind::Enum => (self.variants_of(found).into_iter())
                .flat_map(|variant| {
                    let of = format!(" of `{}`", variant.name);
                    field_places(variant.scope, variant.fields, &of)
                })
                .collect(),
            SymbolKind::Const => (context.consts.iter())
                .filter(|constant| constant.name.name == found.name)
                .map(|constant| Place {
                    name: "its type".to_string(),
                    scope,
                    ty: &constant.ty,
                })
                .collect(),
            SymbolKind::Constraint => (context.constraints.iter())
                .filter(|constraint| constraint.name.name == found.name)
                .flat_map(|constraint| parameter_places(scope, &constraint.parameters, ""))
                .collect(),
            SymbolKind::Function | SymbolKind::Operation | SymbolKind::Translation => {
                (context.functions.iter())
                    .filter(|function| function.name.name == found.name)
                    .flat_map(|function| signature_places(scope, function, None))
                    .collect()
            }
            // An exported service shares the signatures of its operations
            // that other contexts can call.
            SymbolKind::Service => {
                let prefix = format!("{}.", found.name);

                (context.functions.iter())
                    .filter(|function| function.name.name.starts_with(&prefix))
                    .filter(|function| context.exports_operation(&function.name.name))
                    .flat_map(|function| signature_places(scope, function, None))
                    .collect()
            }
            SymbolKind::Port => (context.ports.iter())
                .filter(|port| port.name.name == found.name)
                .flat_map(|port| port.operations.iter())
                .flat_map(|operation| signature_places(scope, operation, Some(operation)))
                .collect(),
            SymbolKind::Adapter => (context.adapters.iter())
                .filter(|adapter| adapter.name.name == found.name)
                .flat_map(|adapter| field_places(scope, &adapter.fields, ""))
                .collect(),
            _ => Vec::new(),
        }
    }

    /// The aggregate of this context, or part of one, that `ty` holds: by
    /// naming it, in a type argument, or in the fields of a value, error,
    /// event or enum of this context that it names. `seen` keeps a type
    /// that holds itself from being followed twice.
    fn leak_in(&self, scope: &Scope, ty: &TypeExpr, seen: &mut HashSet<Resolved>) -> Option<Leak> {
        for argument in &ty.arguments {
            if let Some(leak) = self.leak_in(scope, argument, seen) {
                return Some(leak);
            }
        }

        if is_builtin_type(&type_name(&ty.path)) {
            return None;
        }

        let found = self.find_path(scope, &ty.path)?;

        if let Some(aggregate) = self.owning_aggregate(&found.context, &found.name) {
            return Some(Leak {
                name: found.name,
                aggregate,
                through: None,
            });
        }

        // Another context's types are checked where that context exports them.
        if found.context != scope.context.name.name || !seen.insert(found.clone()) {
            return None;
        }

        let leak = self.held_leak(&found, seen)?;

        Some(Leak {
            through: Some(found.name),
            ..leak
        })
    }

    /// The aggregate, or part of one, that a field of `named` holds.
    fn held_leak(&self, named: &Resolved, seen: &mut HashSet<Resolved>) -> Option<Leak> {
        let fields: Vec<(Scope, &Field)> = match named.kind {
            SymbolKind::Enum => (self.variants_of(named).into_iter())
                .flat_map(|variant| variant.fields.iter().map(move |f| (variant.scope, f)))
                .collect(),
            _ => {
                let scope = self.scope_of(named);
                let fields = self.fields_of(named).unwrap_or(&[]);
                fields.iter().map(|field| (scope, field)).collect()
            }
        };

        (fields.into_iter()).find_map(|(scope, field)| self.leak_in(&scope, &field.ty, seen))
    }
}

/// The places of `fields`, each named "field `x`" and then `of`.
fn field_places<'t>(scope: Scope<'t>, fields: &'t [Field], of: &str) -> Vec<Place<'t>> {
    (fields.iter())
        .map(|field| Place {
            name: format!("field `{}`{of}", field.name.name),
            scope,
            ty: &field.ty,
        })
        .collect()
}

/// The places of `parameters`, each named "parameter `x`" and then `of`.
fn parameter_places<'t>(scope: Scope<'t>, parameters: &'t [Parameter], of: &str) -> Vec<Place<'t>> {
    (parameters.iter())
        .flat_map(|parameter| {
            (parameter.types.iter()).map(move |ty| Place {
                name: format!("parameter `{}`{of}", parameter.name.name),
                scope,
                ty,
            })
        })
        .collect()
}

/// The places of a function's parameters and result. For a port's
/// `operation`, each says which operation it belongs to.
fn signature_places<'t>(
    scope: Scope<'t>,
    function: &'t FunctionDecl,
    operation: Option<&FunctionDecl>,
) -> Vec<Place<'t>> {
    let of = operation.map_or(String::new(), |o| format!(" of `{}`", o.name.name));

    let result = match operation {
        Some(operation) => format!("the result of `{}`", operation.name.name),
        None => "its result".to_string(),
    };

    let parameters = function.parameters.as_deref().unwrap_or(&[]);
    let mut places = parameter_places(scope, parameters, &of);

    if let Some(ty) = &function.return_type {
        places.push(Place {
            name: result,
            scope,
            ty,
        });
    }

    places
}

/// What `place` holds, such as "parameter `room` names aggregate `Room`"
/// or "field `stop` holds `Room.Enemy` of aggregate `Room` through `Stop`".
fn held(place: &str, leak: &Leak) -> String {
    let aggregate = &leak.aggregate;

    let what = if leak.name == *aggregate {
        format!("aggregate `{aggregate}`")
    } else {
        format!("`{}` of aggregate `{aggregate}`", leak.name)
    };

    match &leak.through {
        Some(through) => format!("{place} holds {what} through `{through}`"),
        None => format!("{place} names {what}"),
    }
}

/// Why a repository that keeps `aggregate` stays inside its context.
pub(super) fn repository_reason(aggregate: &str) -> String {
    format!(
        "it keeps aggregate `{aggregate}`, and a repository stays inside its aggregate's context"
    )
}
