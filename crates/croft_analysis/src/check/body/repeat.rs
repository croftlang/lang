//! Loops and `break`, in services and adapters only, and `spawn`, in
//! services only.

use croft_syntax::ast::{Expr, ExprKind, LoopCounter};
use croft_syntax::Span;

use super::{BodyChecker, BodyKind};
use crate::facts::Meaning;
use crate::symbols::SymbolKind;
use crate::types::Type;

impl<'c, 'a> BodyChecker<'c, 'a> {
    /// `loop`, in services and adapters only (not the domain's body), with an
    /// optional counter.
    pub(super) fn check_loop(
        &mut self,
        counter: Option<&LoopCounter>,
        block: &Expr,
        span: Span,
    ) -> Type {
        if self.domain || !matches!(self.kind, BodyKind::Service | BodyKind::Adapter(_)) {
            let message =
                "only services and adapters can loop; use a list method such as `map` here";
            self.error(message, span);
        }

        let ExprKind::Block(statements) = &block.kind else {
            return Type::Unit;
        };

        self.nested(|body| {
            if let Some(counter) = counter {
                body.check_counter(counter);
            }

            body.loops += 1;
            body.block(statements, None);
            body.loops -= 1;

            if let Some(counter) = counter {
                body.check_loop_growth(counter, statements);
            }
        });

        Type::Unit
    }

    /// A counter counts through the values a `Range` allows, and each of its
    /// constraints is one that checks an `Int`.
    pub(super) fn check_counter(&mut self, counter: &LoopCounter) {
        let has_range = counter
            .constraints
            .iter()
            .any(|constraint| !constraint.each && constraint.name.text() == "Range");

        if !has_range {
            let message = "a counted loop needs a `Range` constraint, such as `where Range(0, 9)`";
            self.error(message, counter.name.span);
        }

        for constraint in &counter.constraints {
            self.checker.check_constraint_use(&self.scope, constraint);
            self.checker
                .check_constrained_type(&self.scope, constraint, &Type::Int);

            for argument in &constraint.arguments {
                self.expect(argument, &Type::Int);
            }
        }

        let place = crate::check::constraints::ConstraintPlace::LoopCounter;
        self.checker
            .reject_constraint_errors(&counter.constraints, place);

        self.check_hides_field(&counter.name.name, counter.name.span, "loop counter");
        self.bind(
            &counter.name.name,
            Type::Int,
            false,
            Some(counter.name.span),
        );
        self.keep_constraints(&counter.name.name, &counter.constraints);
    }

    /// `break` is only allowed inside a loop.
    pub(super) fn check_break(&mut self, span: Span) -> Type {
        if self.loops == 0 {
            self.error("`break` can only be used inside a loop", span);
        }

        Type::Unit
    }

    /// `spawn`, in services only (not the domain's body), starting a service
    /// operation that gives back `Unit`.
    pub(super) fn check_spawn(&mut self, call: &Expr, span: Span) -> Type {
        if self.domain || !matches!(self.kind, BodyKind::Service) {
            let message = "only services can spawn a task; start it from a service's operation";
            self.error(message, span);

            // The call would only add an error about where it is.
            return Type::Unit;
        }

        let ty = self.expr(call, None);

        let ExprKind::Call(callee, _) = &call.kind else {
            return Type::Unit;
        };

        let facts = &self.checker.facts;
        let meaning = facts
            .meanings
            .get(&call.id)
            .or_else(|| facts.meanings.get(&callee.id));

        let operation = match meaning {
            Some(Meaning::Declared(found)) if found.kind == SymbolKind::Operation => {
                Some(found.clone())
            }
            _ => None,
        };

        let Some(operation) = operation else {
            if ty != Type::Unknown {
                let message =
                    "`spawn` only starts a service operation, such as `spawn answer(request)`";
                self.error(message, call.span);
            }

            return Type::Unit;
        };

        if ty != Type::Unit && ty != Type::Unknown {
            let message = format!(
                "`spawn` only starts an operation that gives back `Unit`, since nothing waits for its result, but `{}` gives back `{ty}`; have it handle its own errors",
                operation.name
            );
            self.error(message, call.span);
            return Type::Unit;
        }

        self.checker.facts.spawned.insert(operation);

        Type::Unit
    }
}
