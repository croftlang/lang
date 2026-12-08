//! Whether a name is read anywhere in some code, so a `let` that is never
//! read needs no C variable, and whether some code holds a guard.

use croft_syntax::ast::{Expr, ExprKind, Statement};

/// Whether `name` is read in any of these statements.
pub fn statements_use(statements: &[Statement], name: &str) -> bool {
    statements.iter().any(|statement| match statement {
        Statement::Let {
            value, constraints, ..
        } => {
            let arguments = constraints
                .iter()
                .flat_map(|constraint| &constraint.arguments);

            any_uses(arguments, name) || uses(value, name)
        }
        Statement::Set(target, value) => target.name == name || uses(value, name),
        Statement::Expr(value) => uses(value, name),
    })
}

/// Whether any of these statements, or the blocks inside them, `set`s `name`.
pub fn statements_set(statements: &[Statement], name: &str) -> bool {
    statements.iter().any(|statement| match statement {
        Statement::Set(target, value) => target.name == name || sets(value, name),
        Statement::Let { value, .. } | Statement::Expr(value) => sets(value, name),
    })
}

/// Whether `value`, or a block inside it, `set`s `name`.
fn sets(value: &Expr, name: &str) -> bool {
    match &value.kind {
        ExprKind::Block(statements) => statements_set(statements, name),
        ExprKind::If(_, body) | ExprKind::Loop(_, body) | ExprKind::Lambda(_, body) => {
            sets(body, name)
        }
        ExprKind::Match(_, arms) => arms.iter().any(|arm| sets(&arm.value, name)),
        _ => false,
    }
}

/// Whether `name` is read anywhere in `value`. Shorthand fields, such as
/// `{ enemy_id }`, read the name too.
pub fn uses(value: &Expr, name: &str) -> bool {
    match &value.kind {
        ExprKind::Name(found) => found == name,
        ExprKind::Int(_)
        | ExprKind::Float(_)
        | ExprKind::String(_)
        | ExprKind::Bool(_)
        | ExprKind::Break => false,
        ExprKind::Field(inner, _) | ExprKind::Unary(_, inner) | ExprKind::Try(inner) => {
            uses(inner, name)
        }
        ExprKind::Call(callee, arguments) => {
            uses(callee, name) || any_uses(arguments.iter().map(|a| &a.value), name)
        }
        ExprKind::Native(_, arguments) => any_uses(arguments.iter().map(|a| &a.value), name),
        ExprKind::Record(_, fields) | ExprKind::Emit(_, fields) => {
            fields.iter().any(|f| match &f.value {
                Some(value) => uses(value, name),
                None => f.name.name == name,
            })
        }
        ExprKind::With(base, fields) => {
            uses(base, name)
                || fields.iter().any(|f| {
                    f.value
                        .as_ref()
                        .map_or(f.name.name == name, |v| uses(v, name))
                })
        }
        ExprKind::List(items) => any_uses(items.iter(), name),
        ExprKind::Map(entries) => entries.iter().any(|(k, v)| uses(k, name) || uses(v, name)),
        ExprKind::Binary(_, left, right)
        | ExprKind::OrElse(left, right)
        | ExprKind::If(left, right) => uses(left, name) || uses(right, name),
        ExprKind::Lambda(parameters, body) => {
            !parameters.iter().any(|p| p.name == name) && uses(body, name)
        }
        ExprKind::Match(subject, arms) => {
            uses(subject, name) || arms.iter().any(|arm| uses(&arm.value, name))
        }
        ExprKind::Block(statements) => statements_use(statements, name),
        ExprKind::Issue(issue) => {
            uses(&issue.target, name) || any_uses(issue.arguments.iter().map(|a| &a.value), name)
        }
        ExprKind::Loop(counter, body) => {
            let constraints = counter.iter().flat_map(|counter| &counter.constraints);
            let arguments = constraints.flat_map(|constraint| &constraint.arguments);

            any_uses(arguments, name) || uses(body, name)
        }
    }
}

/// Whether `name` is read in any of `values`.
fn any_uses<'e>(values: impl IntoIterator<Item = &'e Expr>, name: &str) -> bool {
    values.into_iter().any(|value| uses(value, name))
}

/// Whether `value` holds a guard anywhere, which can give back the
/// function's value before the rest of it runs.
pub fn has_guard(value: &Expr) -> bool {
    match &value.kind {
        ExprKind::If(..) => true,
        ExprKind::Int(_)
        | ExprKind::Float(_)
        | ExprKind::String(_)
        | ExprKind::Bool(_)
        | ExprKind::Name(_)
        | ExprKind::Break => false,
        ExprKind::Field(inner, _)
        | ExprKind::Unary(_, inner)
        | ExprKind::Try(inner)
        | ExprKind::Lambda(_, inner)
        | ExprKind::Loop(_, inner) => has_guard(inner),
        ExprKind::Call(callee, arguments) => {
            has_guard(callee) || arguments.iter().any(|a| has_guard(&a.value))
        }
        ExprKind::Native(_, arguments) => arguments.iter().any(|a| has_guard(&a.value)),
        ExprKind::Record(_, fields) | ExprKind::Emit(_, fields) => {
            fields.iter().flat_map(|f| &f.value).any(has_guard)
        }
        ExprKind::With(base, fields) => {
            has_guard(base) || fields.iter().flat_map(|f| &f.value).any(has_guard)
        }
        ExprKind::List(items) => items.iter().any(has_guard),
        ExprKind::Map(entries) => entries.iter().any(|(k, v)| has_guard(k) || has_guard(v)),
        ExprKind::Binary(_, left, right) | ExprKind::OrElse(left, right) => {
            has_guard(left) || has_guard(right)
        }
        ExprKind::Match(subject, arms) => {
            has_guard(subject) || arms.iter().any(|arm| has_guard(&arm.value))
        }
        ExprKind::Block(statements) => statements.iter().any(|statement| match statement {
            Statement::Let { value, .. } | Statement::Set(_, value) | Statement::Expr(value) => {
                has_guard(value)
            }
        }),
        ExprKind::Issue(issue) => {
            has_guard(&issue.target) || issue.arguments.iter().any(|a| has_guard(&a.value))
        }
    }
}
