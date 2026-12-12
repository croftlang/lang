//! What a body starts with: its parameters, the ports a service calls, its
//! contract lines, and the type its last line must have.

use croft_syntax::ast::{CalledPort, Expr, ExprKind, Parameter};

use super::BodyChecker;
use crate::check::Checker;
use crate::naming::to_snake_case;
use crate::symbols::SymbolKind;
use crate::types::Type;

impl<'c, 'a> BodyChecker<'c, 'a> {
    /// Brings each parameter into scope with its type.
    pub(super) fn bind_parameters(&mut self, parameters: &[Parameter]) {
        let types: Vec<(String, Type)> = (parameters.iter())
            .map(|p| {
                (
                    p.name.name.clone(),
                    self.checker.parameter_type(&self.scope, p),
                )
            })
            .collect();
        self.chain = self.checker.chain_of(&types, &self.result);

        for parameter in parameters {
            let ty = self.checker.parameter_type(&self.scope, parameter);

            // `mg` in a contract line `mg where Overdose(4000)` is the parameter.
            for again in &parameter.named_in_contract {
                self.note_local(&again.name, &ty, again.span, Some(parameter.name.span));
            }

            self.bind(&parameter.name.name, ty, false, Some(parameter.name.span));
        }
    }

    /// A service sees each port and repository it calls under the name its
    /// `calls` gives it: the declared name, or its alias.
    pub(super) fn bind_calls(&mut self, calls: &[CalledPort]) {
        for called in calls {
            let handle = match self.checker.find_called(&self.scope, called) {
                Some(found) if found.kind == SymbolKind::Repository => Type::Repository(found),
                Some(found) if found.kind == SymbolKind::Channel => Type::Channel(found),
                Some(found) => Type::Port(found),
                None => Type::Unknown,
            };

            self.bind(&called.name.local_name(), handle, false, None);
        }
    }

    /// The name a port or repository in `calls` goes by, when the body wrote
    /// `name` for it instead: its declared name when an alias replaced it, or
    /// the snake_case name ports were once called by.
    pub(super) fn called_port_name(&self, name: &str) -> Option<String> {
        let mut names = self.locals.iter().flat_map(|scope| scope.iter());

        names.find_map(|(local, value)| match &value.ty {
            Type::Port(port) | Type::Repository(port) | Type::Channel(port) => {
                let declared = port.name.as_str();
                let means = name == declared || name == to_snake_case(declared);
                (means && local != name).then(|| local.clone())
            }
            _ => None,
        })
    }

    /// A line of a contract: a constraint such as `from != to`, or with `or`,
    /// `cond or Error { ... }`, failing with that error.
    pub(super) fn check_contract_line(&mut self, line: &Expr) {
        match &line.kind {
            ExprKind::OrElse(condition, error) => {
                self.expect(condition, &Type::Bool);
                self.check_failure(error);
            }
            _ => {
                self.expect(line, &Type::Bool);
            }
        }
    }

    /// A body must give back its declared type; a plain value counts as `Ok`.
    pub(super) fn expect_body(&mut self, value: &Expr) {
        let result = self.result.clone();

        if result.is_unknown() {
            self.expr(value, None);
        } else if let Type::Result(inner, _) = &result {
            let inner = (**inner).clone();
            let found = self.expr(value, Some(&result));

            if !self.accepts(&result, &found, value) && !self.accepts(&inner, &found, value) {
                let at = super::expect::given_back(value).span;
                self.error(super::expect::mismatch(&result, &found), at);
            }
        } else {
            self.expect(value, &result);
        }
    }
}

impl<'a> Checker<'a> {
    /// When the last of `parameters` is a `Next`, what calling it takes and
    /// gives back: the other parameters and `result`, or for a
    /// `Next<Middleware>`, `Middleware`'s parameters but its `Next`, and its
    /// result.
    pub(in crate::check) fn chain_of(
        &self,
        parameters: &[(String, Type)],
        result: &Type,
    ) -> Option<(Vec<(String, Type)>, Type)> {
        let (last, others) = parameters.split_last()?;

        match &last.1 {
            Type::Next(None) => Some((others.to_vec(), result.clone())),
            Type::Next(Some(chain)) => {
                let (parameters, result) = self.signature_parts(chain);
                let (_, others) = parameters.split_last()?;

                Some((others.to_vec(), result))
            }
            _ => None,
        }
    }
}
