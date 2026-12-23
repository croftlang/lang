//! Which functions may write their result in parts: a record made straight
//! in the function's own result writes one field at a time, so a field
//! written early could change what a later field reads, if the caller had
//! given it a place one of its arguments reads from. Callers give such a
//! function a place of its own.
//!
//! A large `let` that a function's body gives back is made straight in
//! the function's result, too. That's safe while nothing read after the
//! `let` starts could point into the result: when every argument it might
//! borrow from is read before then, a caller can pass the place it sets as
//! both an argument and the result, as `text = trimmed(text)` does,
//! and the function has read all of the argument before it writes.
//! Otherwise the function counts as made in parts, so no caller passes a
//! result place one of its arguments reads from.

use croft_analysis::types::Resolved;
use croft_analysis::Meaning;
use croft_analysis::Type;
use croft_syntax::ast::{Expr, ExprKind, Statement};

use crate::function::usage;
use crate::function::usage::any_expr;
use crate::Generator;

impl Generator<'_> {
    /// Whether `function` may write its result in parts: it can give back a
    /// record it makes, or the result of a function that may.
    pub fn made_in_parts(&self, function: &Resolved) -> bool {
        if let Some(known) = self.made_in_parts.borrow().get(function) {
            return *known;
        }

        // Functions don't call themselves, but a guess is kept while the
        // body is walked, so a walk always ends.
        (self.made_in_parts.borrow_mut()).insert(function.clone(), true);

        let made = (self.function_decl(function))
            .and_then(|decl| decl.body.as_ref())
            .is_none_or(|body| self.gives_record(body))
            || self.result_let_reads_arguments(function);

        (self.made_in_parts.borrow_mut()).insert(function.clone(), made);
        made
    }

    /// Whether `function`, giving back `result`, an option or a result
    /// small enough to be cleared whole, writes all of it on every way out:
    /// each value it gives back is made there as `Ok`, `Err`, `Some` or
    /// `None`, which is made whole, or a call to a function that does the same. A `?` writes
    /// only a failure and its error, a `let` kept in the result's value is
    /// written apart, and a loop may give back from inside, so a function
    /// with any of them doesn't count.
    pub fn fills_result(&self, function: &Resolved, result: &Type) -> bool {
        if !matches!(result, Type::Option(_) | Type::Result(..)) || self.copied_in_parts(result) {
            return false;
        }

        if let Some(known) = self.fills_result.borrow().get(function) {
            return *known;
        }

        // Functions don't call themselves, but a guess is kept while the
        // body is walked, so a walk always ends.
        (self.fills_result.borrow_mut()).insert(function.clone(), false);

        let fills = (self.function_decl(function)).is_some_and(|decl| {
            decl.body.as_ref().is_some_and(|body| {
                Generator::length_names(&decl.return_constraints).is_none()
                    && !any_expr(body, &mut |value| {
                        matches!(value.kind, ExprKind::Try(_) | ExprKind::Loop(..))
                    })
                    && self.gives_whole(body, result)
            })
        });

        (self.fills_result.borrow_mut()).insert(function.clone(), fills);
        fills
    }

    /// Whether `value`, a value a function gives back as `result`, is made
    /// whole wherever it's given back.
    fn gives_whole(&self, value: &Expr, result: &Type) -> bool {
        let made = |meaning: Option<&Meaning>| matches!(meaning, Some(Meaning::Builtin(name)) if ["Ok", "Err", "Some", "None"].contains(&name.as_str()));

        match &value.kind {
            ExprKind::Name(_) => made(self.facts.meaning(value.id)),
            ExprKind::Call(..) => match self.facts.meaning(value.id) {
                Some(Meaning::Declared(found)) => self.fills_result(found, result),
                meaning => made(meaning),
            },
            ExprKind::If(_, block) => self.gives_whole(block, result),
            ExprKind::Match(_, arms) => arms.iter().all(|arm| self.gives_whole(&arm.value, result)),
            ExprKind::Block(statements) => {
                let guards = statements.iter().all(|statement| match statement {
                    // A guard gives back its block's value.
                    Statement::Expr(Expr {
                        kind: ExprKind::If(_, block),
                        ..
                    }) => self.gives_whole(block, result),
                    _ => true,
                });

                guards
                    && matches!(statements.last(), Some(Statement::Expr(last)) if self.gives_whole(last, result))
            }
            _ => false,
        }
    }

    /// Whether `value`, the value a function gives back, can be a record
    /// made there or the result of a function that's made in parts.
    fn gives_record(&self, value: &Expr) -> bool {
        match &value.kind {
            // A native is C of its own, which may write as it reads.
            ExprKind::Record(..) | ExprKind::Native(..) => true,
            ExprKind::Block(statements) => {
                statements.iter().any(|statement| match statement {
                    // A guard gives back its block's value.
                    Statement::Expr(Expr {
                        kind: ExprKind::If(_, block),
                        ..
                    }) => self.gives_record(block),
                    _ => false,
                }) || matches!(statements.last(), Some(Statement::Expr(last)) if self.gives_record(last))
            }
            ExprKind::Match(_, arms) => arms.iter().any(|arm| self.gives_record(&arm.value)),
            ExprKind::Call(..) => match self.facts.meaning(value.id) {
                Some(Meaning::Declared(found)) => self.made_in_parts(found),
                // Ports, built-ins and variants never make a
                // record in the result they're given.
                Some(Meaning::Method | Meaning::Builtin(_) | Meaning::Variant(..)) => false,
                // A function held as a value, `next` or a chain can run a
                // lambda that does.
                _ => true,
            },
            _ => false,
        }
    }

    /// Whether `function` keeps a large `let` its body gives back in its
    /// result, and reads, from where that `let` starts, an argument that
    /// may point into the place a caller gives for the result. An argument
    /// passed by value, such as a number, can't, and neither can a `let`
    /// made only from those; anything else passed by pointer or borrowed,
    /// and any `let` made from one, which may borrow from it, can.
    fn result_let_reads_arguments(&self, function: &Resolved) -> bool {
        let Some(decl) = self.function_decl(function) else {
            return false;
        };

        let Some(Expr {
            kind: ExprKind::Block(statements),
            ..
        }) = decl.body.as_ref()
        else {
            return false;
        };

        let Some(index) = self.result_let_index(statements) else {
            return false;
        };

        let result = (self.result_of(function))
            .unwrap_or_else(|| self.function_result(&function.context, decl));

        if !self.is_large(&result) {
            return false;
        }

        // The names that may point into a caller's place: each argument
        // that isn't a number or the like, and each `let` before the
        // result's that reads one and isn't one either.
        let mut borrowing: Vec<String> = (self.parameters_of(function).into_iter())
            .filter(|(_, ty)| !self.is_scalar(ty))
            .map(|(name, _)| name)
            .collect();

        for statement in &statements[..index] {
            let Statement::Let { name, value, .. } = statement else {
                continue;
            };

            let ty = self.facts.kept_as(value.id);
            let reads = borrowing.iter().any(|read| usage::uses(value, read));

            if reads && !self.is_scalar(ty) {
                borrowing.push(name.name.clone());
            }
        }

        let rest = &statements[index..];

        (borrowing.iter()).any(|name| usage::statements_use(rest, name))
    }

    /// The place among `statements`, a function's body, of the `let` it
    /// gives back: its last line is just that `let`'s name, and no guard
    /// after the `let` can give back some other value first, which might
    /// read the `let` while it writes the result.
    pub(crate) fn result_let_index(&self, statements: &[Statement]) -> Option<usize> {
        let Some(Statement::Expr(Expr {
            kind: ExprKind::Name(given),
            ..
        })) = statements.last()
        else {
            return None;
        };

        let index = (statements.iter()).rposition(
            |statement| matches!(statement, Statement::Let { name, .. } if name.name == *given),
        )?;

        let after = &statements[index + 1..];
        let returns_early = usage::statement_values(after)
            .any(|value| usage::any_expr(value, &mut |inner| self.is_value_guard(inner)));

        (!returns_early).then_some(index)
    }

    /// Whether `value` is a guard whose block gives a value back, which
    /// leaves the function with it.
    fn is_value_guard(&self, value: &Expr) -> bool {
        let ExprKind::If(_, block) = &value.kind else {
            return false;
        };

        let ExprKind::Block(statements) = &block.kind else {
            return false;
        };

        let Some(Statement::Expr(last)) = statements.last() else {
            return false;
        };

        let is_step = matches!(
            last.kind,
            ExprKind::If(..) | ExprKind::Loop(..) | ExprKind::Break
        );

        !is_step && *self.facts.type_of(last.id) != Type::Unit
    }
}
