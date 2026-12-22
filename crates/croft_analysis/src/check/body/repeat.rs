//! Loops and `break`, in services and adapters only, and `spawn`, in
//! services only.

use croft_syntax::ast::{Expr, ExprKind, LoopCounter, Statement};
use croft_syntax::Span;

use super::BodyChecker;
use crate::facts::Meaning;
use crate::types::Type;

impl<'c, 'a> BodyChecker<'c, 'a> {
    /// `loop`, with an optional counter.
    pub(super) fn check_loop(
        &mut self,
        counter: Option<&LoopCounter>,
        block: &Expr,
        _span: Span,
    ) -> Type {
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
            let message = "a counted loop needs a `Range` constraint, such as `& Range(0, 9)`";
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

        self.check_hides_module_let(&counter.name.name, counter.name.span, "loop counter");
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

    /// `spawn`, starting a `@task` function. The function it's written in
    /// must be `@io`, which the effects check says.
    pub(super) fn check_spawn(&mut self, call: &Expr, _span: Span) -> Type {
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
            Some(Meaning::Declared(found)) if self.checker.is_task(found) => Some(found.clone()),
            _ => None,
        };

        let Some(operation) = operation else {
            if ty != Type::Unknown {
                let message =
                    "`spawn` only starts a function with `@task` above it, such as `spawn answer(request)`";
                self.error(message, call.span);
            }

            return Type::Unit;
        };

        if ty != Type::Unit && ty != Type::Unknown {
            let message = format!(
                "`spawn` only starts a task that gives back `Unit`, since nothing waits for its result, but `{}` gives back `{ty}`; have it handle its own errors",
                operation.name
            );
            self.error(message, call.span);
            return Type::Unit;
        }

        self.checker.facts.spawned.insert(operation);

        Type::Unit
    }
}

/// Whether `value` is a `loop` that never ends: one with no counter and no
/// `break` of its own, so nothing written after it can run.
pub(super) fn never_ends(value: &Expr) -> bool {
    match &value.kind {
        ExprKind::Loop(None, body) => !breaks_out(body),
        _ => false,
    }
}

/// Whether a `break` in `value`, part of a loop's body, ends that loop: one
/// that isn't inside a loop or lambda of its own there.
fn breaks_out(value: &Expr) -> bool {
    match &value.kind {
        ExprKind::Break => true,
        ExprKind::Loop(..) | ExprKind::Lambda(..) => false,
        _ => value.children().into_iter().any(breaks_out),
    }
}

/// Where `statement` starts, for an error about the whole line.
pub(super) fn statement_span(statement: &Statement) -> Span {
    match statement {
        Statement::Let { name, .. } | Statement::Set(name, _) => name.span,
        Statement::Expr(value) => value.span,
    }
}
