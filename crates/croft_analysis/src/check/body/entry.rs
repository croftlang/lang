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
    /// services, commands, factories, policies, adapters and the contracts
    /// of ports.
    pub(in crate::check) fn check_bodies(&mut self, context: &'a Context) {
        let scope = Scope {
            context,
            aggregate: None,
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
                FunctionKind::Service | FunctionKind::Domain => BodyKind::Service,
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

        for aggregate in &context.aggregates {
            let scope = Scope {
                context,
                aggregate: Some(&aggregate.name.name),
                service: None,
                arguments: &[],
                instance: None,
            };

            let name = &aggregate.name.name;
            self.check_starting_values(scope, name, &aggregate.fields);

            for entity in &aggregate.entities {
                let owner = format!("{name}.{}", entity.name.name);
                self.check_starting_values(scope, &owner, &entity.fields);
            }

            for record in aggregate.errors.iter().chain(&aggregate.events) {
                let owner = format!("{name}.{}", record.name.name);
                self.check_starting_values(scope, &owner, &record.fields);
            }

            if self.is_faulty(&context.name.name, name) {
                continue;
            }

            for command in &aggregate.commands {
                self.check_function_body(scope, BodyKind::Command(aggregate), command);
            }

            for factory in &aggregate.factories {
                self.check_function_body(scope, BodyKind::Factory(aggregate), factory);
            }
        }

        for policy in &context.policies {
            let event = self
                .resolve(&scope, &policy.event)
                .map_or(Type::Unknown, Type::Named);

            let mut body = BodyChecker::new(self, scope, BodyKind::Policy, Type::Unknown);
            body.bind("event", event, false, None);
            body.expr(&policy.body, None);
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

    /// Checks a function, service, command or factory body against the type it
    /// gives back and the errors it can fail with.
    pub(super) fn check_function_body(
        &mut self,
        scope: Scope<'a>,
        kind: BodyKind<'a>,
        function: &FunctionDecl,
    ) {
        let result = match (kind, &function.return_type) {
            (BodyKind::Command(aggregate), _) => {
                let errors = format!("{}.Error", aggregate.name.name);

                let errors = self
                    .lookup(&scope.context.name.name, &errors)
                    .map_or(Type::Unknown, Type::Named);

                Type::result(Type::Unit, errors)
            }
            (BodyKind::Factory(aggregate), _) => {
                let made = self
                    .lookup(&scope.context.name.name, &aggregate.name.name)
                    .map_or(Type::Unknown, Type::Named);

                let errors = format!("{}.Error", aggregate.name.name);

                let errors = self
                    .lookup(&scope.context.name.name, &errors)
                    .map_or(Type::Unknown, Type::Named);

                Type::result(made, errors)
            }
            (_, Some(ty)) => self.lower_type(&scope, ty),
            // A domain's body can pass up any error; the program then stops with it.
            (_, None) if function.kind == FunctionKind::Domain => Type::domain_result(),
            (_, None) => Type::Unit,
        };

        let parameters = function.parameters.as_deref().unwrap_or(&[]);

        // A result's constraints read no parameters: they are checked where
        // the result is given back, once the parameters are gone.
        let mut results = BodyChecker::new(self, scope, BodyKind::Constant, result.clone());

        for constraint in &function.return_constraints {
            results.check_result_constraint_arguments(constraint, &result, parameters);
        }

        let mut body = BodyChecker::new(self, scope, kind, result.clone());
        body.domain = function.kind == FunctionKind::Domain;
        body.bind_parameters(parameters);
        body.check_constraint_arguments(parameters);

        if matches!(function.kind, FunctionKind::Service | FunctionKind::Domain) {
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

        match (&function.body, kind, &result) {
            // A factory's body is the aggregate itself; `?` and `or` fail the factory.
            (Some(value), BodyKind::Factory(_), Type::Result(made, _)) => {
                body.expect(value, made);
            }
            (Some(value), _, _) => body.expect_body(value),
            (None, _, _) => {}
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

impl<'c, 'a> BodyChecker<'c, 'a> {}
