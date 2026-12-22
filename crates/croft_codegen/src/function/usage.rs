//! Whether a name is read anywhere in some code, so a `let` that is never
//! read needs no C variable, whether some code holds a guard, and which names
//! some code `set`s.

use std::collections::HashSet;

use croft_syntax::ast::{Expr, ExprKind, Identifier, InterpolatedPart, Statement};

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

/// Whether every `name = ...` among these statements, or in the blocks
/// inside them, is `name = name.set(place, item)`, which changes one
/// item and keeps the list as long as it was.
pub fn only_items_set(statements: &[Statement], name: &str) -> bool {
    let mut only_items = true;

    for statement in statements {
        each_set(statement, &mut |target, value| {
            if target.name == name && !sets_one_item(value, name) {
                only_items = false;
            }
        });
    }

    only_items
}

/// Whether `value` is `name.set(place, item)`.
fn sets_one_item(value: &Expr, name: &str) -> bool {
    let ExprKind::Call(callee, arguments) = &value.kind else {
        return false;
    };

    let ExprKind::Field(receiver, method) = &callee.kind else {
        return false;
    };

    method.name == "set"
        && arguments.len() == 2
        && matches!(&receiver.kind, ExprKind::Name(read) if read == name)
}

/// Whether a `name = ...` whose value reads `name` itself sits in a loop
/// or a lambda among these statements, so `name` can grow each time round
/// with no end the compiler can see.
pub fn sets_from_itself_in_loop(statements: &[Statement], name: &str) -> bool {
    statements_grow(statements, name, false)
}

/// Whether one of these statements, inside a loop when `in_loop`, sets
/// `name` from itself, as `sets_from_itself_in_loop` says.
fn statements_grow(statements: &[Statement], name: &str, in_loop: bool) -> bool {
    statements.iter().any(|statement| match statement {
        Statement::Set(target, value) => {
            (in_loop && target.name == name && uses(value, name)) || grows_in(value, name, in_loop)
        }
        Statement::Let { value, .. } | Statement::Expr(value) => grows_in(value, name, in_loop),
    })
}

/// Whether a block inside `value` sets `name` from itself in a loop.
fn grows_in(value: &Expr, name: &str, in_loop: bool) -> bool {
    match &value.kind {
        ExprKind::Block(statements) => statements_grow(statements, name, in_loop),
        ExprKind::If(_, body) => grows_in(body, name, in_loop),
        ExprKind::Loop(_, body) | ExprKind::Lambda(_, body) => grows_in(body, name, true),
        ExprKind::Match(_, arms) => arms.iter().any(|arm| grows_in(&arm.value, name, in_loop)),
        _ => false,
    }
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

/// For each statement, the names it and every statement after it `set`,
/// in the blocks inside them too: the first holds every name the
/// statements set, the last only those the last one sets.
pub fn set_from_each(statements: &[Statement]) -> Vec<HashSet<String>> {
    let mut each = vec![HashSet::new(); statements.len()];
    let mut after = HashSet::new();

    for (index, statement) in statements.iter().enumerate().rev() {
        names_set(statement, &mut after);
        each[index] = after.clone();
    }

    each
}

/// Adds the names `statement`, or a block inside it, `set` to `names`.
fn names_set(statement: &Statement, names: &mut HashSet<String>) {
    each_set(statement, &mut |target, _| {
        names.insert(target.name.clone());
    });
}

/// Calls `visit` with the name and value of `statement`, if it's a `set`,
/// and of every `set` in a block anywhere inside it.
fn each_set(statement: &Statement, visit: &mut dyn FnMut(&Identifier, &Expr)) {
    match statement {
        Statement::Set(target, value) => {
            visit(target, value);
            each_set_in(value, visit);
        }
        Statement::Let { value, .. } | Statement::Expr(value) => each_set_in(value, visit),
    }
}

/// Calls `visit` with the name and value of every `set` in a block
/// anywhere inside `value`.
fn each_set_in(value: &Expr, visit: &mut dyn FnMut(&Identifier, &Expr)) {
    let mut inside = |value: &Expr| each_set_in(value, visit);

    match &value.kind {
        ExprKind::Block(statements) => {
            for statement in statements {
                each_set(statement, visit);
            }
        }
        ExprKind::Name(_)
        | ExprKind::Int(_)
        | ExprKind::Float(_)
        | ExprKind::String(_)
        | ExprKind::Bool(_)
        | ExprKind::Break => {}
        ExprKind::Field(inner, _)
        | ExprKind::Unary(_, inner)
        | ExprKind::Try(inner)
        | ExprKind::Spawn(inner) => {
            inside(inner);
        }
        ExprKind::Call(callee, arguments) => {
            inside(callee);
            arguments
                .iter()
                .for_each(|argument| inside(&argument.value));
        }
        ExprKind::Native(_, arguments) => {
            arguments
                .iter()
                .for_each(|argument| inside(&argument.value));
        }
        ExprKind::Record(_, fields) => {
            fields
                .iter()
                .filter_map(|f| f.value.as_ref())
                .for_each(inside);
        }
        ExprKind::With(base, fields) => {
            inside(base);
            fields
                .iter()
                .filter_map(|f| f.value.as_ref())
                .for_each(inside);
        }
        ExprKind::List(items) => items.iter().for_each(inside),
        ExprKind::Interpolated(parts) => parts
            .iter()
            .filter_map(InterpolatedPart::value)
            .for_each(inside),
        ExprKind::Map(entries) => entries.iter().for_each(|(key, value)| {
            inside(key);
            inside(value);
        }),
        ExprKind::Binary(_, left, right)
        | ExprKind::OrElse(left, right)
        | ExprKind::If(left, right) => {
            inside(left);
            inside(right);
        }
        ExprKind::Lambda(_, body) | ExprKind::Loop(_, body) => inside(body),
        ExprKind::Match(subject, arms) => {
            inside(subject);
            arms.iter().for_each(|arm| inside(&arm.value));
        }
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
        ExprKind::Field(inner, _)
        | ExprKind::Unary(_, inner)
        | ExprKind::Try(inner)
        | ExprKind::Spawn(inner) => uses(inner, name),
        ExprKind::Call(callee, arguments) => {
            uses(callee, name) || any_uses(arguments.iter().map(|a| &a.value), name)
        }
        ExprKind::Native(_, arguments) => any_uses(arguments.iter().map(|a| &a.value), name),
        ExprKind::Record(_, fields) => fields.iter().any(|f| match &f.value {
            Some(value) => uses(value, name),
            None => f.name.name == name,
        }),
        ExprKind::With(base, fields) => {
            uses(base, name)
                || fields.iter().any(|f| {
                    f.value
                        .as_ref()
                        .map_or(f.name.name == name, |v| uses(v, name))
                })
        }
        ExprKind::List(items) => any_uses(items.iter(), name),
        ExprKind::Interpolated(parts) => {
            any_uses(parts.iter().filter_map(InterpolatedPart::value), name)
        }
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

/// Whether `value` works something out from the number `name` itself,
/// rather than only passing it on: as an operand of an operator, as what a
/// `match` tests, as an argument to a method such as `get`, or as an end of
/// a loop counter's constraint. Those are what a narrower C type makes
/// cheaper; passing it whole to a function or into a string doesn't gain.
pub fn computes_with(value: &Expr, name: &str) -> bool {
    let is_name = |value: &Expr| matches!(&value.kind, ExprKind::Name(found) if found == name);

    any_expr(value, &mut |value| match &value.kind {
        ExprKind::Binary(_, left, right) => is_name(left) || is_name(right),
        ExprKind::Unary(_, inner) | ExprKind::Match(inner, _) => is_name(inner),
        ExprKind::Call(callee, arguments) => {
            matches!(callee.kind, ExprKind::Field(..))
                && arguments.iter().any(|argument| is_name(&argument.value))
        }
        ExprKind::Loop(Some(counter), _) => (counter.constraints.iter())
            .flat_map(|constraint| &constraint.arguments)
            .any(is_name),
        _ => false,
    })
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
        | ExprKind::Spawn(inner)
        | ExprKind::Lambda(_, inner)
        | ExprKind::Loop(_, inner) => has_guard(inner),
        ExprKind::Call(callee, arguments) => {
            has_guard(callee) || arguments.iter().any(|a| has_guard(&a.value))
        }
        ExprKind::Native(_, arguments) => arguments.iter().any(|a| has_guard(&a.value)),
        ExprKind::Record(_, fields) => fields.iter().flat_map(|f| &f.value).any(has_guard),
        ExprKind::With(base, fields) => {
            has_guard(base) || fields.iter().flat_map(|f| &f.value).any(has_guard)
        }
        ExprKind::List(items) => items.iter().any(has_guard),
        ExprKind::Interpolated(parts) => parts
            .iter()
            .filter_map(InterpolatedPart::value)
            .any(has_guard),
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
    }
}

/// Whether `test` holds for `value` or any expression inside it, blocks,
/// lambdas and loops included.
pub fn any_expr(value: &Expr, test: &mut dyn FnMut(&Expr) -> bool) -> bool {
    if test(value) {
        return true;
    }

    let mut inside = |value: &Expr| any_expr(value, test);

    match &value.kind {
        ExprKind::Name(_)
        | ExprKind::Int(_)
        | ExprKind::Float(_)
        | ExprKind::String(_)
        | ExprKind::Bool(_)
        | ExprKind::Break => false,
        ExprKind::Field(inner, _)
        | ExprKind::Unary(_, inner)
        | ExprKind::Try(inner)
        | ExprKind::Spawn(inner)
        | ExprKind::Lambda(_, inner)
        | ExprKind::Loop(_, inner) => inside(inner),
        ExprKind::Call(callee, arguments) => {
            inside(callee) || arguments.iter().any(|argument| inside(&argument.value))
        }
        ExprKind::Native(_, arguments) => arguments.iter().any(|argument| inside(&argument.value)),
        ExprKind::Record(_, fields) => fields.iter().filter_map(|f| f.value.as_ref()).any(inside),
        ExprKind::With(base, fields) => {
            inside(base) || fields.iter().filter_map(|f| f.value.as_ref()).any(inside)
        }
        ExprKind::List(items) => items.iter().any(inside),
        ExprKind::Interpolated(parts) => {
            parts.iter().filter_map(InterpolatedPart::value).any(inside)
        }
        ExprKind::Map(entries) => entries
            .iter()
            .any(|(key, value)| inside(key) || inside(value)),
        ExprKind::Binary(_, left, right)
        | ExprKind::OrElse(left, right)
        | ExprKind::If(left, right) => inside(left) || inside(right),
        ExprKind::Match(subject, arms) => {
            inside(subject) || arms.iter().any(|arm| inside(&arm.value))
        }
        ExprKind::Block(statements) => statements.iter().any(|statement| match statement {
            Statement::Let { value, .. } | Statement::Set(_, value) | Statement::Expr(value) => {
                inside(value)
            }
        }),
    }
}

/// The values the statements hold: each `let`'s and `set`'s value, and
/// each expression.
pub fn statement_values(statements: &[Statement]) -> impl Iterator<Item = &Expr> {
    statements.iter().map(|statement| match statement {
        Statement::Let { value, .. } | Statement::Set(_, value) | Statement::Expr(value) => value,
    })
}

/// Whether a `break` in `body`, a loop's body, ends that loop: one that
/// isn't inside a loop or lambda of its own there.
pub fn breaks_out(body: &Expr) -> bool {
    let inside = |value: &Expr| breaks_out(value);

    match &body.kind {
        ExprKind::Break => true,
        ExprKind::Name(_)
        | ExprKind::Int(_)
        | ExprKind::Float(_)
        | ExprKind::String(_)
        | ExprKind::Bool(_)
        | ExprKind::Loop(..)
        | ExprKind::Lambda(..) => false,
        ExprKind::Field(inner, _)
        | ExprKind::Unary(_, inner)
        | ExprKind::Try(inner)
        | ExprKind::Spawn(inner) => inside(inner),
        ExprKind::Call(callee, arguments) => {
            inside(callee) || arguments.iter().any(|argument| inside(&argument.value))
        }
        ExprKind::Native(_, arguments) => arguments.iter().any(|argument| inside(&argument.value)),
        ExprKind::Record(_, fields) => fields.iter().filter_map(|f| f.value.as_ref()).any(inside),
        ExprKind::With(base, fields) => {
            inside(base) || fields.iter().filter_map(|f| f.value.as_ref()).any(inside)
        }
        ExprKind::List(items) => items.iter().any(inside),
        ExprKind::Interpolated(parts) => {
            parts.iter().filter_map(InterpolatedPart::value).any(inside)
        }
        ExprKind::Map(entries) => entries
            .iter()
            .any(|(key, value)| inside(key) || inside(value)),
        ExprKind::Binary(_, left, right)
        | ExprKind::OrElse(left, right)
        | ExprKind::If(left, right) => inside(left) || inside(right),
        ExprKind::Match(subject, arms) => {
            inside(subject) || arms.iter().any(|arm| inside(&arm.value))
        }
        ExprKind::Block(statements) => statement_values(statements).any(inside),
    }
}
