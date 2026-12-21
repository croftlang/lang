//! Which bodies are checked, and what each starts with in scope. A service's
//! operation sees its service's other operations by their own names.

use croft_syntax::ast::{FunctionDecl, FunctionKind, Parameter};

use super::{BodyChecker, BodyKind};
use crate::check::{Checker, Scope};
use crate::program::Context;
use crate::symbols::split_name;
use crate::types::Type;

impl<'a> Checker<'a> {
    /// Checks every body in a context: constants, constraints, functions,
    /// services, adapters and the contracts of ports.
    pub(in crate::check) fn check_bodies(&mut self, context: &'a Context) {
        let scope = Scope {
            context,
            service: None,
            arguments: &[],
            instance: None,
        };

        for constant in &context.consts {
            let ty = self.lower_type(&scope, &constant.ty);
            let key = (context.name.name.clone(), constant.name.name.clone());
            let set = self.target_constants.get(&key).cloned();
            let mut body = BodyChecker::new(self, scope, BodyKind::Constant, ty.clone());

            // A value the target sets is checked against the constant's
            // type and constraints, and reported where croft.toml sets it.
            if let Some(set) = set {
                body.check_constant_setting(constant, &ty, &set);
                continue;
            }

            body.expect(&constant.value, &ty);
            body.check_constant_constraints(constant, &ty);
        }

        // A generic template's starting values are checked in each instance.
        for value in context
            .values
            .iter()
            .filter(|v| v.type_parameters.is_empty())
        {
            let scope = self.instance_scope(context, &value.name.name);
            self.check_starting_values(scope, &value.name.name, &value.fields);
        }

        for error in &context.errors {
            self.check_starting_values(scope, &error.name.name, &error.fields);
        }

        for constraint in &context.constraints {
            let mut body = BodyChecker::new(self, scope, BodyKind::Constraint, Type::Bool);
            body.bind_parameters(&constraint.parameters);
            body.expect(&constraint.body, &Type::Bool);
        }

        // A generic template is checked as each of its instances.
        for function in context
            .functions
            .iter()
            .filter(|f| f.type_parameters.is_empty())
        {
            if self.is_faulty(&context.name.name, &function.name.name) {
                continue;
            }

            let kind = match function.kind {
                FunctionKind::Service => BodyKind::Service,
                _ => BodyKind::Function,
            };

            let mut scope = self.instance_scope(context, &function.name.name);

            if function.kind != FunctionKind::Service {
                self.check_function_body(scope, kind, function);
                continue;
            }

            scope.service = split_name(&function.name.name).map(|(service, _)| service);

            let before = self.references.borrow().len();
            self.check_function_body(scope, kind, function);
            let references = self.references.borrow()[before..].to_vec();

            self.check_sibling_calls(scope, function, &references);
        }

        // A named signature has no body, but a lambda given as a value of
        // one checks its constraints when it starts, as a function that
        // fits it does, so their arguments and errors are checked here.
        for signature in &context.signatures {
            if self.is_faulty(&context.name.name, &signature.name.name) {
                continue;
            }

            let service = split_name(&signature.name.name).map(|(service, _)| service);
            self.check_signature_constraints(Scope { service, ..scope }, signature);
        }

        for adapter in &context.adapters {
            self.check_adapter_bodies(scope, adapter);
        }

        // A port operation's contract reads only its parameters.
        let ports: Vec<_> = (context.ports.iter())
            .filter(|port| !self.is_faulty(&context.name.name, &port.name.name))
            .collect();

        for operation in ports.into_iter().flat_map(|port| &port.operations) {
            let parameters = operation.parameters.as_deref().unwrap_or(&[]);
            let mut body = BodyChecker::new(self, scope, BodyKind::Function, Type::Bool);
            body.bind_parameters(parameters);
            body.check_constraint_arguments(parameters);

            for line in &operation.preconditions {
                body.expect(line, &Type::Bool);
            }
        }
    }

    /// Checks a function or service body against the type it gives back and
    /// the errors it can fail with.
    pub(super) fn check_function_body(
        &mut self,
        scope: Scope<'a>,
        kind: BodyKind<'a>,
        function: &FunctionDecl,
    ) {
        let result = match &function.return_type {
            Some(ty) => self.lower_type(&scope, ty),
            None => Type::Unit,
        };

        let parameters = function.parameters.as_deref().unwrap_or(&[]);

        // A result's constraints read no parameters: they are checked where
        // the result is given back, once the parameters are gone.
        let mut results = BodyChecker::new(self, scope, BodyKind::Constant, result.clone());

        for constraint in &function.return_constraints {
            results.check_result_constraint_arguments(constraint, &result, parameters);
        }

        let mut body = BodyChecker::new(self, scope, kind, result);
        body.bind_parameters(parameters);
        body.check_constraint_arguments(parameters);

        if function.kind == FunctionKind::Service {
            body.bind_calls(&function.calls);
        }

        for precondition in &function.preconditions {
            body.check_contract_line(precondition);
        }

        // A parameter's constraint with `or` fails the call with its error.
        for parameter in function.parameters.iter().flatten() {
            for error in parameter
                .constraints
                .iter()
                .filter_map(|c| c.error.as_ref())
            {
                body.check_failure(error);
            }
        }

        if let Some(value) = &function.body {
            body.expect_body(value);
        }
    }

    /// Checks the arguments of a named signature's constraints, on its
    /// parameters and its result, and the error each one with `or` fails
    /// with, as `check_function_body` does for a function's.
    fn check_signature_constraints(&mut self, scope: Scope<'a>, signature: &FunctionDecl) {
        let result =
            (signature.return_type.as_ref()).map_or(Type::Unit, |ty| self.lower_type(&scope, ty));

        let parameters = signature.parameters.as_deref().unwrap_or(&[]);
        let mut results = BodyChecker::new(self, scope, BodyKind::Constant, result.clone());

        for constraint in &signature.return_constraints {
            results.check_result_constraint_arguments(constraint, &result, parameters);
        }

        let mut body = BodyChecker::new(self, scope, BodyKind::Function, result);
        body.bind_parameters(parameters);
        body.check_constraint_arguments(parameters);

        for parameter in parameters {
            for error in (parameter.constraints.iter()).filter_map(|c| c.error.as_ref()) {
                body.check_failure(error);
            }
        }
    }

    /// The type of a parameter, from its first written type.
    pub(crate) fn parameter_type(&self, scope: &Scope, parameter: &Parameter) -> Type {
        parameter
            .types
            .first()
            .map_or(Type::Unknown, |ty| self.lower_type(scope, ty))
    }
}
