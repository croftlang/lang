//! Fresh ids for the expressions of an instance, so facts about them are
//! kept apart from the template's and every other instance's.

use croft_syntax::ast::{Expr, ExprKind, InterpolatedPart, Statement};
use croft_syntax::SourceId;

/// Gives every expression in `value` a new id from `source`, and writes the
/// type arguments into the types of its `let`s.
pub fn renumber(
    value: &mut Expr,
    source: SourceId,
    next: &mut u32,
    types: &dyn Fn(&mut croft_syntax::ast::TypeExpr),
) {
    value.id.source = source;
    value.id.index = *next;
    *next += 1;

    let mut each = |child: &mut Expr| renumber(child, source, next, types);

    match &mut value.kind {
        ExprKind::Int(_)
        | ExprKind::Float(_)
        | ExprKind::String(_)
        | ExprKind::Bool(_)
        | ExprKind::Name(_)
        | ExprKind::Break => {}
        ExprKind::Map(entries) => {
            for (key, entry) in entries {
                each(key);
                each(entry);
            }
        }
        ExprKind::Field(inner, _)
        | ExprKind::Unary(_, inner)
        | ExprKind::Try(inner)
        | ExprKind::Spawn(inner)
        | ExprKind::Lambda(_, inner) => each(inner),
        ExprKind::Call(callee, arguments) => {
            each(callee);

            for argument in arguments {
                each(&mut argument.value);
            }
        }
        ExprKind::Record(_, fields) | ExprKind::Emit(_, fields) => {
            for field in fields {
                if let Some(value) = &mut field.value {
                    each(value);
                }
            }
        }
        ExprKind::With(base, fields) => {
            each(base);

            for field in fields {
                if let Some(value) = &mut field.value {
                    each(value);
                }
            }
        }
        ExprKind::List(items) => items.iter_mut().for_each(each),
        ExprKind::Interpolated(parts) => parts
            .iter_mut()
            .filter_map(InterpolatedPart::value_mut)
            .for_each(each),
        ExprKind::Binary(_, left, right)
        | ExprKind::OrElse(left, right)
        | ExprKind::If(left, right) => {
            each(left);
            each(right);
        }
        ExprKind::Match(subject, arms) => {
            each(subject);

            for arm in arms {
                each(&mut arm.value);
            }
        }
        ExprKind::Loop(_, body) => each(body),
        ExprKind::Block(statements) => {
            for statement in statements {
                match statement {
                    Statement::Let {
                        ty,
                        constraints,
                        value,
                        ..
                    } => {
                        if let Some(ty) = ty {
                            types(ty);
                            super::instantiate::lift(ty, constraints);
                            in_type_constraints(ty, &mut each);
                        }

                        for constraint in constraints {
                            constraint.arguments.iter_mut().for_each(&mut each);

                            if let Some(error) = &mut constraint.error {
                                each(error);
                            }
                        }

                        each(value);
                    }
                    Statement::Set(_, value) | Statement::Expr(value) => each(value),
                }
            }
        }
        ExprKind::Issue(issue) => {
            each(&mut issue.target);

            for argument in &mut issue.arguments {
                each(&mut argument.value);
            }
        }
        ExprKind::Native(_, arguments) => {
            for argument in arguments {
                each(&mut argument.value);
            }
        }
    }
}

/// Calls `each` on the arguments of every type argument's constraint in
/// `ty`, however deep.
fn in_type_constraints(ty: &mut croft_syntax::ast::TypeExpr, each: &mut dyn FnMut(&mut Expr)) {
    for argument in &mut ty.arguments {
        if let Some(constraint) = &mut argument.constraint {
            constraint.arguments.iter_mut().for_each(&mut *each);

            if let Some(error) = &mut constraint.error {
                each(error);
            }
        }

        in_type_constraints(argument, each);
    }
}
