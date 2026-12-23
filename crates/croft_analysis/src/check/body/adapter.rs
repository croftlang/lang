//! Adapters: their operations, whose parameter and return types come from
//! the port function they fill.

use croft_syntax::ast::AdapterDecl;

use super::{BodyChecker, BodyKind};
use crate::check::{Checker, Scope};
use crate::types::Type;

impl<'a> Checker<'a> {
    /// An adapter operation's parameter and return types come from its port.
    pub(super) fn check_adapter_bodies(&mut self, scope: Scope<'a>, adapter: &'a AdapterDecl) {
        let Some(port) = self.resolve(&scope, &adapter.port) else {
            return;
        };

        let expected_operations = self.operations_of(&port);

        for operation in &adapter.operations {
            let name = format!("{}.{}", adapter.name.name, operation.name.name);

            if self.is_faulty(&scope.context.name.name, &name) {
                continue;
            }

            let Some(expected) = expected_operations
                .iter()
                .find(|op| op.name == operation.name.name)
            else {
                continue;
            };

            let result = expected.result.clone();

            let parameters: Vec<(String, Type)> = (expected.parameters.iter())
                .map(|(name, ty, _)| (name.clone(), ty.clone()))
                .collect();

            let written = operation.parameters.as_deref().unwrap_or_default();

            let mut body = BodyChecker::new(self, scope, BodyKind::Adapter, result.clone());

            let names = operation
                .parameters
                .iter()
                .flatten()
                .map(|p| (p.name.name.clone(), p.name.span));

            for ((name, span), (_, ty)) in names.zip(parameters.iter().cloned()) {
                body.check_hides_module_let(&name, span, "parameter");
                body.bind(&name, ty, false, Some(span));
                body.parameters.push(name);
            }

            // A `let` may keep its `Length` from the parameter the result's
            // `Length` names, in the result's room.
            body.result_length = super::let_constraints::length_name(&operation.return_constraints)
                .filter(|named| body.parameters.iter().any(|p| p == named))
                .map(str::to_string);

            // The constraints an adapter writes read names as its body
            // does. Its result's may read its parameters, as its port's do.
            for (parameter, (_, ty)) in written.iter().zip(&parameters) {
                for constraint in &parameter.constraints {
                    body.check_arguments_of(constraint, ty);
                }
            }

            // On a `Result`, they're about the value it holds.
            let kept = match &result {
                Type::Result(value, _) => value.as_ref().clone(),
                other => other.clone(),
            };

            for constraint in &operation.return_constraints {
                body.check_arguments_of(constraint, &kept);
            }

            // An adapter counts as `@io`, so it may call ports too.
            body.bind_calls(&operation.calls);

            if let Some(value) = &operation.body {
                body.expect_body(value);
            }
        }
    }
}
