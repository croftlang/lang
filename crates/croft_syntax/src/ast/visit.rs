//! Walking every constraint use in a file, wherever it's written: on a
//! field, parameter, result or identity, on a type argument in any of their
//! types, after `invariant`, and on a `let` or loop counter inside any body.

use super::{
    ConstraintUse, Expr, ExprKind, Field, File, FunctionDecl, InterpolatedPart, Invariant,
    Parameter, Statement, TypeExpr,
};

/// Calls `each` with every constraint use in `file` and the name of the
/// context or domain it's written in.
pub fn each_constraint_use(file: &mut File, each: &mut dyn FnMut(&str, &mut ConstraintUse)) {
    use super::ContextItem;

    for context in &mut file.contexts {
        let name = context.name.name.clone();
        let mut each = |constraint: &mut ConstraintUse| each(&name, constraint);

        for item in &mut context.items {
            match item {
                ContextItem::Export(_) | ContextItem::Import(_) => {}
                ContextItem::Value(value) => {
                    in_fields(&mut value.fields, &mut each);
                    in_invariants(&mut value.invariants, &mut each);
                }
                ContextItem::Enum(enum_decl) => {
                    for variant in &mut enum_decl.variants {
                        in_fields(&mut variant.fields, &mut each);
                    }
                }
                ContextItem::Error(error) => in_fields(&mut error.fields, &mut each),
                ContextItem::Const(constant) => in_expr(&mut constant.value, &mut each),
                ContextItem::Identity(identity) => {
                    identity.constraints.iter_mut().for_each(&mut each);
                }
                ContextItem::Signature(signature) => in_function(signature, &mut each),
                ContextItem::Constraint(constraint) => {
                    in_parameters(&mut constraint.parameters, &mut each);
                    in_expr(&mut constraint.body, &mut each);
                }
                ContextItem::Aggregate(aggregate) => {
                    in_fields(&mut aggregate.fields, &mut each);
                    in_invariants(&mut aggregate.invariants, &mut each);

                    for entity in &mut aggregate.entities {
                        in_fields(&mut entity.fields, &mut each);
                        in_invariants(&mut entity.invariants, &mut each);
                    }

                    for record in (aggregate.errors.iter_mut()).chain(&mut aggregate.events) {
                        in_fields(&mut record.fields, &mut each);
                    }

                    let functions = aggregate.commands.iter_mut();
                    for function in functions.chain(&mut aggregate.factories) {
                        in_function(function, &mut each);
                    }
                }
                ContextItem::Function(function) => in_function(function, &mut each),
                ContextItem::Service(service) => {
                    for operation in &mut service.operations {
                        in_function(operation, &mut each);
                    }

                    for signature in &mut service.signatures {
                        in_function(signature, &mut each);
                    }
                }
                ContextItem::Policy(policy) => in_expr(&mut policy.body, &mut each),
                ContextItem::Port(port) => {
                    for operation in &mut port.operations {
                        in_function(operation, &mut each);
                    }
                }
                ContextItem::Adapter(adapter) => {
                    in_fields(&mut adapter.fields, &mut each);

                    for operation in &mut adapter.operations {
                        in_function(operation, &mut each);
                    }
                }
                ContextItem::Repository(repository) => {
                    for operation in repository.operations.iter_mut().flatten() {
                        in_function(operation, &mut each);
                    }
                }
                ContextItem::Channel(channel) => {
                    channel.constraints.iter_mut().for_each(&mut each);
                }
            }
        }
    }

    for domain in &mut file.domains {
        let name = domain.name.name.clone();
        in_expr(&mut domain.body, &mut |constraint| each(&name, constraint));
    }
}

/// The constraints on each field, and in each starting value.
fn in_fields(fields: &mut [Field], each: &mut dyn FnMut(&mut ConstraintUse)) {
    for field in fields {
        field.constraints.iter_mut().for_each(&mut *each);
        in_type(&mut field.ty, each);

        if let Some(value) = &mut field.value {
            in_expr(value, each);
        }
    }
}

/// The constraint each invariant keeps, and any in its error.
fn in_invariants(invariants: &mut [Invariant], each: &mut dyn FnMut(&mut ConstraintUse)) {
    for invariant in invariants {
        each(&mut invariant.constraint);

        if let Some(error) = &mut invariant.error {
            in_expr(error, each);
        }
    }
}

/// The constraints on each parameter.
fn in_parameters(parameters: &mut [Parameter], each: &mut dyn FnMut(&mut ConstraintUse)) {
    for parameter in parameters {
        parameter.constraints.iter_mut().for_each(&mut *each);
        parameter.types.iter_mut().for_each(|ty| in_type(ty, each));
    }
}

/// The constraint on each type argument in `ty`, however deep:
/// `Length(0, 8)` in `List<String where Length(0, 8)>`.
fn in_type(ty: &mut TypeExpr, each: &mut dyn FnMut(&mut ConstraintUse)) {
    for argument in &mut ty.arguments {
        if let Some(constraint) = &mut argument.constraint {
            each(constraint);
        }

        in_type(argument, each);
    }
}

/// A function's parameters, result, contract lines and body.
fn in_function(function: &mut FunctionDecl, each: &mut dyn FnMut(&mut ConstraintUse)) {
    if let Some(parameters) = &mut function.parameters {
        in_parameters(parameters, each);
    }

    function.return_constraints.iter_mut().for_each(&mut *each);

    if let Some(ty) = &mut function.return_type {
        in_type(ty, each);
    }

    for line in &mut function.preconditions {
        in_expr(line, each);
    }

    if let Some(body) = &mut function.body {
        in_expr(body, each);
    }
}

/// Every `let` and loop counter in an expression, however deep.
fn in_expr(value: &mut Expr, each: &mut dyn FnMut(&mut ConstraintUse)) {
    match &mut value.kind {
        ExprKind::Int(_)
        | ExprKind::Float(_)
        | ExprKind::String(_)
        | ExprKind::Bool(_)
        | ExprKind::Name(_)
        | ExprKind::Break => {}
        ExprKind::Map(entries) => {
            for (key, entry) in entries {
                in_expr(key, each);
                in_expr(entry, each);
            }
        }
        ExprKind::Field(inner, _)
        | ExprKind::Unary(_, inner)
        | ExprKind::Try(inner)
        | ExprKind::Spawn(inner)
        | ExprKind::Lambda(_, inner) => in_expr(inner, each),
        ExprKind::Call(callee, arguments) => {
            in_expr(callee, each);

            for argument in arguments {
                in_expr(&mut argument.value, each);
            }
        }
        ExprKind::Native(_, arguments) => {
            for argument in arguments {
                in_expr(&mut argument.value, each);
            }
        }
        ExprKind::Record(_, fields) | ExprKind::Emit(_, fields) => {
            for value in fields.iter_mut().filter_map(|field| field.value.as_mut()) {
                in_expr(value, each);
            }
        }
        ExprKind::With(base, fields) => {
            in_expr(base, each);

            for value in fields.iter_mut().filter_map(|field| field.value.as_mut()) {
                in_expr(value, each);
            }
        }
        ExprKind::List(items) => {
            for item in items {
                in_expr(item, each);
            }
        }
        ExprKind::Interpolated(parts) => {
            for value in parts.iter_mut().filter_map(InterpolatedPart::value_mut) {
                in_expr(value, each);
            }
        }
        ExprKind::Binary(_, left, right)
        | ExprKind::OrElse(left, right)
        | ExprKind::If(left, right) => {
            in_expr(left, each);
            in_expr(right, each);
        }
        ExprKind::Match(subject, arms) => {
            in_expr(subject, each);

            for arm in arms {
                in_expr(&mut arm.value, each);
            }
        }
        ExprKind::Loop(counter, body) => {
            if let Some(counter) = counter {
                counter.constraints.iter_mut().for_each(&mut *each);
            }

            in_expr(body, each);
        }
        ExprKind::Block(statements) => {
            for statement in statements {
                match statement {
                    Statement::Let {
                        ty,
                        constraints,
                        value,
                        ..
                    } => {
                        constraints.iter_mut().for_each(&mut *each);

                        if let Some(ty) = ty {
                            in_type(ty, each);
                        }

                        in_expr(value, each);
                    }
                    Statement::Set(_, value) | Statement::Expr(value) => in_expr(value, each),
                }
            }
        }
        ExprKind::Issue(issue) => {
            in_expr(&mut issue.target, each);

            for argument in &mut issue.arguments {
                in_expr(&mut argument.value, each);
            }
        }
    }
}
