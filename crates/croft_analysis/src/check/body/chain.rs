//! Chains: `next(ctx)`, which runs the rest of the chain a body is part
//! of, passing a `next` on, and `middleware.run(ctx, end)`, which runs a
//! list of a named signature that takes a `Next<Handler>` as a chain that
//! ends with `end`, a `Handler`.

use croft_syntax::ast::{Argument, ExprId};
use croft_syntax::Span;

use super::BodyChecker;
use crate::facts::Meaning;
use crate::types::{Resolved, Type};

impl<'c, 'a> BodyChecker<'c, 'a> {
    /// `next(ctx)`: takes what the chain's end takes, and gives back what
    /// it does.
    pub(super) fn call_next(
        &mut self,
        id: ExprId,
        name: &str,
        arguments: &[Argument],
        span: Span,
    ) -> Type {
        let Some((parameters, result)) = self.chain.clone() else {
            for argument in arguments {
                self.expr(&argument.value, None);
            }

            return Type::Unknown;
        };

        self.check_arguments(arguments, &parameters, name, span, false);
        self.note(Some(id), Meaning::CallNext);

        result
    }

    /// A function that takes a `Next`, called with this body's `next`,
    /// must name the same end, so the rest of the chain is run as it
    /// expects.
    pub(super) fn check_next_passed(&mut self, function: &Resolved, span: Span) {
        let Some(decl) = self.checker.function_decl(function) else {
            return;
        };

        let scope = self.checker.scope_of(function);
        let theirs = (decl.parameters.iter().flatten().last())
            .map(|p| self.checker.parameter_type(&scope, p));

        let (Some(Type::Next(Some(theirs))), Some(ours)) = (theirs, self.next_end()) else {
            return;
        };

        if theirs == ours {
            return;
        }

        let message = format!(
            "`{}` runs the rest of a chain that ends with `{}`, and the `next` here is for one that ends with `{}`",
            function.name, theirs.name, ours.name
        );
        self.error(message, span);
    }

    /// The named signature that ends the chain this body's `next` runs the
    /// rest of, if it has one.
    fn next_end(&self) -> Option<Resolved> {
        (self.locals.iter().rev())
            .flat_map(|scope| scope.values())
            .find_map(|local| match &local.ty {
                Type::Next(Some(end)) => Some(end.clone()),
                _ => None,
            })
    }

    /// `middleware.run(ctx, last)`: the arguments the chain's end takes,
    /// then a value of the end, which runs when the last item calls `next`.
    pub(super) fn run_chain(
        &mut self,
        id: ExprId,
        signature: &Resolved,
        arguments: &[Argument],
        span: Span,
    ) -> Type {
        let (parameters, _) = self.checker.signature_parts(signature);

        let Some((_, Type::Next(Some(end)))) = parameters.last().cloned() else {
            let message = format!(
                "`run` runs a list as a chain, and a `{}` takes no `Next` to run the rest with",
                signature.name
            );
            self.error(message, span);
            self.unknown_arguments(arguments);
            return Type::Unknown;
        };

        let (given_parameters, result) = self.checker.signature_parts(&end);

        let Some((last, given)) = arguments.split_last() else {
            let message = format!(
                "`run` takes what a `{}` takes, then the `{}` that ends the chain",
                end.name, end.name
            );
            self.error(message, span);
            return Type::Unknown;
        };

        self.check_operation_signature_call(signature, span);
        self.check_arguments(given, &given_parameters, "run", span, false);
        self.expect(&last.value, &Type::Signature(end.clone()));
        self.note(Some(id), Meaning::RunChain(signature.clone(), end));

        result
    }
}
