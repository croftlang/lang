//! Chains: `next(ctx)`, which runs the rest of the chain a body is part
//! of, passing a `next` on, and `middleware.run(ctx, last)`, which runs a
//! list of a named signature that takes a `Next` as a chain.

use croft_syntax::ast::{Argument, ExprId};
use croft_syntax::Span;

use super::BodyChecker;
use crate::facts::Meaning;
use crate::symbols::SymbolKind;
use crate::types::{Resolved, Type};

impl<'c, 'a> BodyChecker<'c, 'a> {
    /// `next(ctx)`: takes the body's other parameters, and gives back what
    /// the body does.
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
    /// must take the same other parameters and give back the same type, so
    /// the rest of the chain is run as it expects.
    pub(super) fn check_next_passed(&mut self, function: &Resolved, span: Span) {
        let Some(decl) = self.checker.function_decl(function) else {
            return;
        };

        let scope = self.checker.scope_of(function);
        let parameters: Vec<(String, Type)> = (decl.parameters.iter().flatten())
            .map(|p| (p.name.name.clone(), self.checker.parameter_type(&scope, p)))
            .collect();
        let result =
            (decl.return_type.as_ref()).map_or(Type::Unit, |t| self.checker.lower_type(&scope, t));

        let Some(theirs) = self.checker.chain_of(&parameters, &result) else {
            return;
        };

        let Some(ours) = self.chain.clone() else {
            return;
        };

        if same_shape(&theirs, &ours) {
            return;
        }

        let message = format!(
            "`{}` takes a `Next` for {}, and the `next` here is for {}",
            function.name,
            shape_text(&theirs),
            shape_text(&ours)
        );
        self.error(message, span);
    }

    /// `middleware.run(ctx, last)`: the arguments `signature` takes before
    /// its `Next`, then a value of a named signature that takes those and
    /// gives back the same, which runs when the last item calls `next`.
    pub(super) fn run_chain(
        &mut self,
        id: ExprId,
        signature: &Resolved,
        arguments: &[Argument],
        span: Span,
    ) -> Type {
        let (parameters, result) = self.checker.signature_parts(signature);
        let Some(shape) = self.checker.chain_of(&parameters, &result) else {
            let message = format!(
                "`run` runs a list as a chain, and a `{}` takes no `Next` to run the rest with",
                signature.name
            );
            self.error(message, span);
            self.unknown_arguments(arguments);
            return Type::Unknown;
        };

        let Some((last, given)) = arguments.split_last() else {
            let message = format!(
                "`run` takes what a `{}` takes before its `Next`, then what runs at the end of the chain",
                signature.name
            );
            self.error(message, span);
            return Type::Unknown;
        };

        self.check_arguments(given, &shape.0, "run", span, false);

        let ends = self.chain_ends(&shape);

        let [end] = ends.as_slice() else {
            let message = if ends.is_empty() {
                format!(
                    "what runs at the end of the chain is a value of a named signature that \
                     takes {} and gives back `{}`, and there's none: declare one",
                    parameter_types(&shape.0),
                    shape.1
                )
            } else {
                let names: Vec<String> = ends.iter().map(|end| format!("`{}`", end.name)).collect();

                format!(
                    "more than one named signature fits the end of the chain, {}: give a value \
                     of one of them, held in a `let` of that type",
                    names.join(" and ")
                )
            };

            // The end isn't checked further: with no type to give it, a
            // function named there would only be reported again.
            self.error(message, last.value.span);
            return Type::Unknown;
        };

        let end = end.clone();
        self.expect(&last.value, &Type::Signature(end.clone()));
        self.note(Some(id), Meaning::RunChain(signature.clone(), end));

        shape.1
    }

    /// The named signatures a chain of `shape` can end with: those that
    /// take its parameters, with no `Next`, and give back its result. One
    /// of the type a value is written as counts, wherever it's declared.
    fn chain_ends(&self, shape: &(Vec<(String, Type)>, Type)) -> Vec<Resolved> {
        let mut ends = Vec::new();

        for context in self.checker.program.contexts.values() {
            for signature in &context.signatures {
                let found = Resolved {
                    context: context.name.name.clone(),
                    name: signature.name.name.clone(),
                    kind: SymbolKind::Signature,
                };

                let (parameters, result) = self.checker.signature_parts(&found);

                if same_shape(&(parameters, result), shape) {
                    ends.push(found);
                }
            }
        }

        ends.sort_by(|a, b| (&a.context, &a.name).cmp(&(&b.context, &b.name)));
        ends
    }
}

/// Whether two chains take the same types and give back the same.
fn same_shape(a: &(Vec<(String, Type)>, Type), b: &(Vec<(String, Type)>, Type)) -> bool {
    let types = |shape: &(Vec<(String, Type)>, Type)| -> Vec<Type> {
        shape.0.iter().map(|(_, ty)| ty.clone()).collect()
    };

    types(a) == types(b) && a.1 == b.1
}

/// `(Context)` for parameters of those types.
fn parameter_types(parameters: &[(String, Type)]) -> String {
    let types: Vec<String> = parameters.iter().map(|(_, ty)| ty.to_string()).collect();

    format!("`({})`", types.join(", "))
}

/// `a function that takes `(Context)` and gives back `Body``.
fn shape_text(shape: &(Vec<(String, Type)>, Type)) -> String {
    format!(
        "a function that takes {} and gives back `{}`",
        parameter_types(&shape.0),
        shape.1
    )
}
