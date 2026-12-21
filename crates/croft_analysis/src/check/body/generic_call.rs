//! Calls to generic functions: their type parameters worked out from the
//! arguments, and the instance for them called like any function.

use croft_syntax::ast::{Argument, ExprId, Identifier, TypeExpr};
use croft_syntax::Span;

use super::BodyChecker;
use crate::check::declared::placed_at;
use crate::check::type_arguments::{with_constraints_of, Matched};
use crate::facts::Meaning;
use crate::types::{Resolved, Type};

impl<'c, 'a> BodyChecker<'c, 'a> {
    /// A call to a generic function: works out its type arguments, then calls
    /// the instance for them.
    pub(super) fn call_generic(
        &mut self,
        id: ExprId,
        template: &Resolved,
        arguments: &[Argument],
        span: Span,
        expected: Option<&Type>,
    ) -> Type {
        let Some(declaration) = self.checker.generic_function(template) else {
            return Type::Unknown;
        };

        let parameters = declaration.parameters.as_deref().unwrap_or(&[]);
        let template_scope = self.checker.scope_of(template);
        let mut bound = Matched::default();

        // What the call must give back says the most, as with
        // `let ids: List<RoomId> = both(2, 5)`, so it is matched first.
        if let (Some(written), Some(expected)) = (&declaration.return_type, expected) {
            let parameters = &declaration.type_parameters;
            self.checker
                .match_type(&template_scope, written, expected, parameters, &mut bound);
        }

        let mut given_unknown = false;

        for (index, argument) in arguments.iter().enumerate() {
            let parameter = match &argument.name {
                Some(name) => parameters.iter().find(|p| p.name.name == name.name),
                None => parameters.get(index),
            };

            let found = self.expr(&argument.value, None);
            given_unknown |= found.is_unknown();

            if let Some(written) = parameter.and_then(|p| p.types.first()) {
                let parameters = &declaration.type_parameters;
                self.checker
                    .match_type(&template_scope, written, &found, parameters, &mut bound);
            }
        }

        let Some(arguments_types) = self.type_arguments(
            &declaration.type_parameters,
            &bound,
            given_unknown,
            template,
            span,
        ) else {
            return Type::Unknown;
        };

        let Ok(instance) = self
            .checker
            .instance(&self.scope, template, arguments_types)
        else {
            return Type::Unknown;
        };

        self.note(Some(id), Meaning::Declared(instance.clone()));

        self.call_declared(&instance, arguments, span)
    }

    /// The type arguments for a template's parameters, written out from
    /// where its instance is made, once each has been worked out, and placed
    /// at `span`, the use that works them out, so a mistake one makes in the
    /// instance is reported there. Reports
    /// the first that hasn't, unless something given is already unknown,
    /// since what made it unknown was reported where it was written.
    pub(super) fn type_arguments(
        &mut self,
        parameters: &[Identifier],
        bound: &Matched,
        given_unknown: bool,
        template: &Resolved,
        span: Span,
    ) -> Option<Vec<TypeExpr>> {
        let context = &template.context;
        let mut arguments = Vec::new();

        for parameter in parameters {
            // A type argument keeps the constraints it was given with, as
            // `String & Length(0, 8)` from a `Pair<Int, String & Length(0, 8)>`.
            let written = (bound.types.get(&parameter.name))
                .and_then(|ty| self.checker.type_expr_of(ty, context))
                .map(|ty| match bound.written.get(&parameter.name) {
                    Some(shape) => with_constraints_of(ty, shape),
                    None => ty,
                });

            match written {
                Some(written) => arguments.push(placed_at(written, span)),
                None if given_unknown => return None,
                None => {
                    let message = format!(
                        "can't work out `{}` for `{}` from what it's given",
                        parameter.name, template.name
                    );

                    self.error(message, span);
                    return None;
                }
            }
        }

        Some(arguments)
    }
}
