//! Functions, service operations and constraints.

use croft_syntax::ast::{ConstraintDecl, FunctionDecl, FunctionKind};

use super::constraints::ConstraintPlace;
use super::{Checker, Scope};

impl<'a> Checker<'a> {
    /// Checks a function or a service's operation.
    pub(super) fn check_function(&mut self, scope: &Scope<'a>, function: &FunctionDecl) {
        let name = &function.name;
        let span = name.span;

        match &function.parameters {
            Some(parameters) => {
                let takes_next = matches!(
                    function.kind,
                    FunctionKind::Function | FunctionKind::Service
                );
                let place = ConstraintPlace::Parameter;
                self.check_parameters_taking_next(scope, parameters, false, place, takes_next);
            }
            None => {
                self.error(
                    format!("`{}` needs brackets, even with no parameters", name.name),
                    span,
                );
            }
        }

        if let Some(ty) = &function.return_type {
            self.check_type(scope, ty, false);
            let place = ConstraintPlace::Result;
            self.check_constraints(scope, &function.return_constraints, Some(ty), place);
        }

        self.check_calls(scope, function);

        if function.body.is_none() {
            self.error(format!("`{}` needs a body after `=`", name.name), span);
        }
    }

    /// The first parameter of a constraint is the value it checks.
    pub(super) fn check_constraint(&mut self, scope: &Scope<'a>, constraint: &ConstraintDecl) {
        if constraint.parameters.is_empty() {
            let message = format!(
                "constraint `{}` needs the value it checks as its first parameter",
                constraint.name.name
            );

            self.error(message, constraint.name.span);
        }

        self.check_parameters(
            scope,
            &constraint.parameters,
            true,
            ConstraintPlace::Declaration,
        );
    }
}
