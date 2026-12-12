//! Values of a signature: a function named where one is expected, a lambda
//! given as one, and a call to the function a value holds.

use std::collections::{HashMap, HashSet};

use croft_syntax::ast::{Argument, Expr, ExprId, ExprKind};
use croft_syntax::Span;

use super::{BodyChecker, BodyKind};
use crate::facts::Meaning;
use crate::symbols::SymbolKind;
use crate::types::{Resolved, Type};

/// A lambda being checked as a value of a signature: the signature's name,
/// and the names around the lambda, which it can't read, since it's written
/// as a function of its own.
pub(super) struct Lifting {
    pub(super) signature: String,
    pub(super) outside: HashSet<String>,
}

impl<'c, 'a> BodyChecker<'c, 'a> {
    /// `home` where a `Handler` is expected: the function as a value, when
    /// it fits the signature.
    pub(super) fn function_value(
        &mut self,
        id: Option<ExprId>,
        found: Resolved,
        written: &str,
        span: Span,
        expected: Option<&Type>,
    ) -> Type {
        let Some(Type::Signature(signature)) = expected else {
            let message = format!(
                "`{written}` is {}, so it's called, as in `{written}(...)`. To hold it as a value, give it where a named signature's type is written, such as a parameter or a `let` of that type",
                found.kind.describe()
            );

            self.error(message, span);
            return Type::Unknown;
        };

        let signature = signature.clone();

        if found.kind == SymbolKind::Operation {
            if !matches!(self.kind, BodyKind::Service) {
                let message = format!(
                    "`{written}` is a service operation, so only another service operation can hold it as a value"
                );

                self.error(message, span);
                return Type::Unknown;
            }

            self.check_unexported_call(&found, span);
        }

        if !self.checker.is_faulty(&found.context, &found.name) {
            if let Some(reason) = self.checker.misfit(&found, &signature) {
                let message = format!("`{written}` doesn't fit `{}`: {reason}", signature.name);
                self.error(message, span);
                return Type::Unknown;
            }
        }

        self.note(id, Meaning::FunctionValue(found.clone(), signature.clone()));
        self.checker.facts.function_values.insert(found);

        Type::Signature(signature)
    }

    /// `request -> text("Welcome")` where a `Handler` is expected: a lambda
    /// written as a function of its own. It's checked as a function's body,
    /// so it can read only its own parameters, and its result must be the
    /// signature's.
    pub(super) fn lambda_value(&mut self, lambda: &Expr, signature: &Resolved) -> Type {
        let ExprKind::Lambda(written, body) = &lambda.kind else {
            return Type::Unknown;
        };

        let (parameters, result) = self.checker.signature_parts(signature);

        if written.len() != parameters.len() {
            let message = format!(
                "a `{}` takes {}, and this lambda takes {}",
                signature.name,
                crate::naming::counted(parameters.len(), "parameter"),
                written.len()
            );

            self.error(message, lambda.span);
            return Type::Unknown;
        }

        let mut outside: HashSet<String> = (self.locals.iter())
            .flat_map(|scope| scope.keys().cloned())
            .collect();

        if let BodyKind::Command(aggregate) = self.kind {
            outside.extend(aggregate.fields.iter().map(|f| f.name.name.clone()));
        }

        if let BodyKind::Adapter(adapter) = self.kind {
            outside.extend(adapter.fields.iter().map(|f| f.name.name.clone()));
        }

        let error = match &result {
            Type::Result(_, error) => Some((**error).clone()),
            _ => None,
        };

        let lifting = Lifting {
            signature: signature.name.clone(),
            outside,
        };

        let locals = std::mem::replace(&mut self.locals, vec![HashMap::new()]);
        let kind = std::mem::replace(&mut self.kind, BodyKind::Function);
        let outer_result = std::mem::replace(&mut self.result, result.clone());
        let outer_error = std::mem::replace(&mut self.error, error);
        let loops = std::mem::replace(&mut self.loops, 0);
        let outer_lifting = self.lifting.replace(lifting);
        let outer_chain =
            std::mem::replace(&mut self.chain, self.checker.chain_of(&parameters, &result));

        for (parameter, (_, ty)) in written.iter().zip(&parameters) {
            self.bind(&parameter.name, ty.clone(), false, Some(parameter.span));
        }

        self.expect(body, &result);

        self.locals = locals;
        self.kind = kind;
        self.result = outer_result;
        self.error = outer_error;
        self.loops = loops;
        self.lifting = outer_lifting;
        self.chain = outer_chain;

        self.note(Some(lambda.id), Meaning::LambdaValue(signature.clone()));

        Type::Signature(signature.clone())
    }

    /// The message for a lambda given as a value that reads `name` from
    /// around it, if it does.
    pub(super) fn lifted_reads(&self, name: &str) -> Option<String> {
        let lifting = self.lifting.as_ref()?;

        if !lifting.outside.contains(name) {
            return None;
        }

        Some(format!(
            "this lambda reads `{name}`, so it can't be a `{}`: a lambda given as a value can only read its own parameters. Pass `{name}` as a parameter, or use a named function",
            lifting.signature
        ))
    }

    /// `handler(request)` or `route.handler(request)`: a call to the
    /// function `callee` holds. A signature that lists ports can only be
    /// called through in a service operation or the domain.
    pub(super) fn call_value(
        &mut self,
        id: ExprId,
        callee: &Expr,
        signature: &Resolved,
        arguments: &[Argument],
        span: Span,
        callee_checked: bool,
    ) -> Type {
        if !callee_checked {
            self.expr(callee, None);
        }

        let (parameters, result) = self.checker.signature_parts(signature);
        self.check_arguments(arguments, &parameters, &callee.text(), span, false);

        let ports = !self.checker.signature_ports(signature).is_empty();

        if ports && !matches!(self.kind, BodyKind::Service) {
            let message = format!(
                "a `{}` calls ports, so only a service operation or the domain can call one",
                signature.name
            );

            self.error(message, span);
        }

        self.note(Some(id), Meaning::CallValue(signature.clone()));

        result
    }

    /// The signature of the field `name` of a value of `receiver`, when it
    /// has a field of that name that holds one.
    pub(super) fn signature_field(&self, receiver: &Type, name: &str) -> Option<Resolved> {
        let Type::Named(named) = receiver else {
            return None;
        };

        let place = format!("{}.{name}", named.name);

        (self.checker.named_fields(named).into_iter()).find_map(|(at, ty)| match ty {
            Type::Signature(signature) if at == place => Some(signature),
            _ => None,
        })
    }

    /// `==` and `!=` can't compare a value that holds a function.
    pub(super) fn check_comparable(&mut self, ty: &Type, span: Span) {
        if let Type::Signature(signature) = ty {
            let message = format!(
                "can't compare values of `{}`: a function can't be compared",
                signature.name
            );

            self.error(message, span);
            return;
        }

        if let Some(holds) = self.checker.holds_signature(ty) {
            let message =
                format!("can't compare `{ty}`, which {holds}: a function can't be compared");
            self.error(message, span);
        }
    }
}
