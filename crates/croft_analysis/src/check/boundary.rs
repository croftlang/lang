//! Ports.

use std::collections::HashSet;

use croft_syntax::ast::{ExprKind, FunctionDecl, Parameter, PortDecl};

use super::constraints::ConstraintPlace;
use super::{Checker, Scope};
use crate::facts::LocalName;

impl<'a> Checker<'a> {
    /// A port declares operations by signature only, each with a contract
    /// its callers keep, such as `low <= high`.
    pub(super) fn check_port(&mut self, scope: &Scope<'a>, port: &PortDecl) {
        self.check_operations(scope, &port.operations);

        for operation in &port.operations {
            for line in &operation.preconditions {
                let ExprKind::OrElse(_, error) = &line.kind else {
                    continue;
                };

                let message = format!(
                    "a port's contract line must hold, so `{}` can't fail with `{}`; give it a `Result` its adapter fails with",
                    operation.name.name,
                    error.text()
                );

                self.error(message, line.span);
            }
        }
    }

    /// A port's operations, declared by signature only.
    fn check_operations(&mut self, scope: &Scope<'a>, operations: &[FunctionDecl]) {
        let mut seen = HashSet::new();

        for operation in operations {
            let name = &operation.name;

            if !seen.insert(name.name.as_str()) {
                self.error(
                    format!("operation `{}` is declared more than once", name.name),
                    name.span,
                );
            }

            match &operation.parameters {
                Some(parameters) => {
                    self.check_parameters(scope, parameters, false, ConstraintPlace::Declaration);
                    self.note_parameters(scope, parameters);
                }
                None => self.error(
                    format!("`{}` needs brackets, even with no parameters", name.name),
                    name.span,
                ),
            }

            // With no return type, an operation gives back `Unit`.
            if let Some(ty) = &operation.return_type {
                self.check_type(scope, ty, false);
            }

            if operation.body.is_some() {
                let message = format!(
                    "a port only declares `{}`; an adapter gives it a body",
                    name.name
                );

                self.error(message, name.span);
            }
        }
    }

    /// Notes each parameter of an operation declared by signature only, for
    /// editors, as a body notes its own parameters.
    fn note_parameters(&mut self, scope: &Scope, parameters: &[Parameter]) {
        for parameter in parameters {
            let ty = self.parameter_type(scope, parameter);
            let name = &parameter.name;

            self.facts.locals.push(LocalName {
                span: name.span,
                name: name.name.clone(),
                ty,
                defined: Some(name.span),
            });
        }
    }
}
