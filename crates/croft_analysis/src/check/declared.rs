//! What declared types are made of: their fields, variants and errors.

use croft_syntax::ast::{Field, Invariant, TypeExpr};
use croft_syntax::Span;

use super::{Checker, Resolved, Scope};
use crate::standard::type_name;
use crate::symbols::{split_name, SymbolKind};
use crate::types::{Type, MAX_PLACES};

impl<'a> Checker<'a> {
    /// The type a written type stands for. Names that don't resolve were
    /// already reported, so they become `Unknown`.
    pub(super) fn lower_type(&self, scope: &Scope, ty: &TypeExpr) -> Type {
        let argument = |index: usize| {
            ty.arguments
                .get(index)
                .map_or(Type::Unknown, |argument| self.lower_type(scope, argument))
        };

        match type_name(&ty.path).as_str() {
            "Int" => Type::Int,
            "Float" => Type::Float,
            "Decimal" => Type::Decimal(ty.number.unwrap_or(0).clamp(0, MAX_PLACES) as u32),
            "Bool" => Type::Bool,
            "String" => Type::String,
            "Bytes" => Type::Bytes,
            "Unit" => Type::Unit,
            "List" => Type::list(argument(0)),
            "Map" => Type::map(argument(0), argument(1)),
            "Set" => Type::set(argument(0)),
            "Option" => Type::option(argument(0)),
            "Result" => Type::result(argument(0), argument(1)),
            _ => match self.resolve(scope, &ty.path) {
                // The wrong number of type arguments is reported where it's
                // written, and makes no instance.
                Some(found)
                    if (self.generic_value(&found))
                        .is_some_and(|v| v.type_parameters.len() != ty.arguments.len()) =>
                {
                    Type::Unknown
                }
                Some(found) if self.generic_value(&found).is_some() => {
                    let instance = (self.arguments_for_instance(scope, &found, &ty.arguments))
                        .and_then(|arguments| self.instance(&found, arguments));

                    instance.map_or(Type::Unknown, Type::Named)
                }
                Some(found) if found.kind.is_type() => Type::Named(found),
                _ => Type::Unknown,
            },
        }
    }

    /// Type arguments written in `scope`, written out so they mean the same
    /// where the instance of `template` is made, or `None` while one of them
    /// is an instance still to be made. They're written out the way a use
    /// that works them out writes them, so `Pair<Beds, Int>` written by hand
    /// and `Pair { first: beds, second: 1 }` name the same instance. Each
    /// keeps the place it was written, where a mistake it makes in the
    /// instance is reported.
    fn arguments_for_instance(
        &self,
        scope: &Scope,
        template: &Resolved,
        arguments: &[TypeExpr],
    ) -> Option<Vec<TypeExpr>> {
        (arguments.iter())
            .map(|argument| {
                let written =
                    self.type_expr_of(&self.lower_type(scope, argument), &template.context)?;

                if written.text() == argument.text() {
                    return Some(argument.clone());
                }

                Some(placed_at(written, argument.path.span()))
            })
            .collect()
    }

    /// Where a declaration's own names are looked up: its context, its
    /// aggregate if it belongs to one, and the type arguments it was made for
    /// if it's an instance.
    pub(super) fn scope_of(&self, named: &Resolved) -> Scope<'a> {
        let context = &self.program.contexts[&named.context];

        let aggregate = match split_name(&named.name) {
            Some((aggregate, _)) => Some(aggregate),
            None if named.kind == SymbolKind::Aggregate => Some(named.name.as_str()),
            None => None,
        };

        let aggregate = aggregate.and_then(|name| {
            context
                .aggregates
                .iter()
                .find(|a| a.name.name == name)
                .map(|a| a.name.name.as_str())
        });

        let arguments = self.instance_type_arguments(&named.context, &named.name);

        // An operation sees the other operations of its service.
        let service = match named.kind {
            SymbolKind::Operation => split_name(&named.name).and_then(|(service, _)| {
                (context.services.iter())
                    .find(|part| part.name.name == service)
                    .map(|part| part.name.name.as_str())
            }),
            _ => None,
        };

        Scope {
            context,
            aggregate,
            service,
            arguments,
        }
    }

    /// The fields of a value, entity, aggregate, error or event.
    pub(super) fn fields_of(&self, named: &Resolved) -> Option<&'a [Field]> {
        let context = &self.program.contexts[&named.context];

        let (aggregate, member) = match split_name(&named.name) {
            Some((aggregate, member)) => (
                context.aggregates.iter().find(|a| a.name.name == aggregate),
                member,
            ),
            None => (None, named.name.as_str()),
        };

        let fields = match (named.kind, aggregate) {
            (SymbolKind::Value, None) => {
                &context
                    .values
                    .iter()
                    .find(|v| v.name.name == member)?
                    .fields
            }
            (SymbolKind::Error, None) => {
                &context
                    .errors
                    .iter()
                    .find(|e| e.name.name == member)?
                    .fields
            }
            (SymbolKind::Aggregate, _) => {
                &context
                    .aggregates
                    .iter()
                    .find(|a| a.name.name == member)?
                    .fields
            }
            (SymbolKind::Entity, Some(a)) => {
                &a.entities.iter().find(|e| e.name.name == member)?.fields
            }
            (SymbolKind::Error, Some(a)) => {
                &a.errors.iter().find(|e| e.name.name == member)?.fields
            }
            (SymbolKind::Event, Some(a)) => {
                &a.events.iter().find(|e| e.name.name == member)?.fields
            }
            _ => return None,
        };

        Some(fields)
    }

    /// The invariants of a value declared in its context, which every one
    /// the program makes must keep. Other types have none kept this way.
    pub(super) fn value_invariants(&self, named: &Resolved) -> &'a [Invariant] {
        if named.kind != SymbolKind::Value {
            return &[];
        }

        let context = &self.program.contexts[&named.context];

        (context.values.iter())
            .find(|value| value.name.name == named.name)
            .map_or(&[], |value| value.invariants.as_slice())
    }

    /// The type of one field of a named type.
    pub(super) fn field_type(&self, named: &Resolved, field: &str) -> Option<Type> {
        let fields = self.fields_of(named)?;
        let field = fields.iter().find(|f| f.name.name == field)?;
        Some(self.lower_type(&self.scope_of(named), &field.ty))
    }
}

impl<'a> Checker<'a> {}

/// A type written out by the compiler, placed where the type it stands for
/// was written, so a mistake it makes is reported there.
pub(super) fn placed_at(mut ty: TypeExpr, span: Span) -> TypeExpr {
    for segment in &mut ty.path.segments {
        segment.span = span;
    }

    ty.arguments = (ty.arguments.into_iter())
        .map(|argument| placed_at(argument, span))
        .collect();

    ty
}
