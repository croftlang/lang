//! Which functions may write their result in parts: a record made straight
//! in the function's own result writes one field at a time, so a field
//! written early could change what a later field reads, if the caller had
//! given it a place one of its arguments reads from. Callers give such a
//! function a place of its own.

use croft_analysis::types::Resolved;
use croft_analysis::Meaning;
use croft_syntax::ast::{Expr, ExprKind, Statement};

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
            .is_none_or(|body| self.gives_record(body));

        (self.made_in_parts.borrow_mut()).insert(function.clone(), made);
        made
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
                // Ports, repositories, built-ins and variants never make a
                // record in the result they're given.
                Some(Meaning::Method | Meaning::Builtin(_) | Meaning::Variant(..)) => false,
                // A function held as a value, `next` or a chain can run a
                // lambda that does.
                _ => true,
            },
            _ => false,
        }
    }
}
