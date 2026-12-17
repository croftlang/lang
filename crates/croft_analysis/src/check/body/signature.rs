//! Values of a signature: a function named where one is expected, a lambda
//! given as one, which copies what it reads from around it, and a call to
//! the function a value holds.

use std::collections::{HashMap, HashSet};

use croft_syntax::ast::{Argument, Expr, ExprId, ExprKind};
use croft_syntax::Span;

use super::{BodyChecker, BodyKind};
use crate::facts::Meaning;
use crate::symbols::{split_name, SymbolKind};
use crate::types::{Resolved, Type};

/// A lambda being checked as a value of a signature: the signature, the
/// names around the lambda, each with its type, where it's bound and
/// whether a `set` changes it, the fields of the command's aggregate or the
/// adapter, which it can't read, and the names it reads from around it,
/// in the order it first reads them, which are copied when it's made.
pub(super) struct Lifting {
    pub(super) signature: Resolved,
    pub(super) outside: HashMap<String, Outside>,
    pub(super) own_fields: HashSet<String>,
    pub(super) captures: Vec<(String, Type)>,
}

/// A name around a lambda given as a value: its type, where it's bound,
/// and whether a `set` changes it.
#[derive(Clone)]
pub(super) struct Outside {
    ty: Type,
    defined: Option<Span>,
    changed: bool,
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

        // An operation can be held as a named signature written in a
        // service anywhere, since only operations can call through one.
        // Any other holds only functions, which `misfit` reports.
        let held_anywhere = split_name(&signature.name).is_some();

        if found.kind == SymbolKind::Operation {
            if !held_anywhere && !matches!(self.kind, BodyKind::Service) {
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
    /// and its result must be the signature's. Each name it reads from
    /// around it is copied into it, which makes it a closure.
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

        // A lambda inside a closure can read what that closure reads.
        let mut outside: HashMap<String, Outside> =
            (self.lifting.as_ref()).map_or_else(HashMap::new, |l| l.outside.clone());

        for scope in &self.locals {
            for (name, local) in scope {
                let found = Outside {
                    ty: local.ty.clone(),
                    defined: local.defined,
                    changed: local.settable && self.changed.contains(name),
                };

                outside.insert(name.clone(), found);
            }
        }

        let mut own_fields = HashSet::new();

        if let BodyKind::Command(aggregate) = self.kind {
            own_fields.extend(aggregate.fields.iter().map(|f| f.name.name.clone()));
        }

        if let BodyKind::Adapter(adapter) = self.kind {
            own_fields.extend(adapter.fields.iter().map(|f| f.name.name.clone()));
        }

        let error = match &result {
            Type::Result(_, error) => Some((**error).clone()),
            _ => None,
        };

        let lifting = Lifting {
            signature: signature.clone(),
            outside,
            own_fields,
            captures: Vec::new(),
        };

        // A lambda given as a named signature written in a service is
        // checked as an operation that calls the signature's ports.
        let in_service = split_name(&signature.name).is_some();
        let lambda_kind = match in_service {
            true => BodyKind::Service,
            false => BodyKind::Function,
        };

        for parameter in written {
            self.check_hides_field(&parameter.name, parameter.span, "lambda's parameter");
        }

        let locals = std::mem::replace(&mut self.locals, vec![HashMap::new()]);
        let kind = std::mem::replace(&mut self.kind, lambda_kind);
        let outer_result = std::mem::replace(&mut self.result, result.clone());
        let outer_error = std::mem::replace(&mut self.error, error);
        let loops = std::mem::replace(&mut self.loops, 0);
        let outer_lifting = self.lifting.replace(lifting);
        let outer_chain = std::mem::replace(&mut self.chain, self.checker.chain_of(&parameters));

        if in_service {
            if let Some(decl) = self.checker.signature_decl(signature) {
                self.bind_calls(&decl.calls);
            }
        }

        for (parameter, (_, ty)) in written.iter().zip(&parameters) {
            self.bind(&parameter.name, ty.clone(), false, Some(parameter.span));
        }

        self.expect(body, &result);

        self.locals = locals;
        self.kind = kind;
        self.result = outer_result;
        self.error = outer_error;
        self.loops = loops;
        self.chain = outer_chain;

        let captures = std::mem::replace(&mut self.lifting, outer_lifting)
            .map_or_else(Vec::new, |lifting| lifting.captures);

        // What a closure inside another reads from around the outer one,
        // the outer one copies too, so it has it to give.
        for (name, ty) in &captures {
            if self.local(name).is_none() {
                if let Some(lifting) = self.lifting.as_mut() {
                    if !lifting.captures.iter().any(|(kept, _)| kept == name) {
                        lifting.captures.push((name.clone(), ty.clone()));
                    }
                }
            }
        }

        if !captures.is_empty() {
            self.checker.facts.captures.insert(lambda.id, captures);
            self.checker.facts.closing.insert(signature.clone());
        }

        self.note(Some(lambda.id), Meaning::LambdaValue(signature.clone()));

        Type::Signature(signature.clone())
    }

    /// A name a lambda given as a value reads from around it: its type,
    /// once it's noted as copied into the closure, or `None` when it isn't
    /// one. What the closure can't keep is reported, and is `Unknown`.
    pub(super) fn captured(&mut self, id: Option<ExprId>, name: &str, span: Span) -> Option<Type> {
        let lifting = self.lifting.as_ref()?;
        let wanted = lifting.signature.name.clone();

        if lifting.own_fields.contains(name) && !lifting.outside.contains_key(name) {
            let message = format!(
                "this lambda reads `{name}`, a field of what's being changed, so it can't be a `{wanted}`: copy it into a `let` first, and read that"
            );
            self.error(message, span);
            return Some(Type::Unknown);
        }

        let found = lifting.outside.get(name)?.clone();
        let signature = lifting.signature.clone();

        let cannot = match &found.ty {
            Type::Next(_) => Some("a `Next`, which is only valid while its chain runs"),
            Type::Port(_) => Some("a port"),
            Type::Repository(_) => Some("a repository"),
            Type::Channel(_) => Some("a channel"),
            _ => None,
        };

        if let Some(what) = cannot {
            let message = format!(
                "this lambda reads `{name}`, {what}, so it can't be a `{wanted}`: a lambda given as a value can only copy values"
            );
            self.error(message, span);
            return Some(Type::Unknown);
        }

        if found.changed {
            let message = format!(
                "this lambda reads `{name}`, which a `set` changes, so the copy it keeps could be out of date: give it a `let` of the value it needs"
            );
            self.error(message, span);
            return Some(Type::Unknown);
        }

        if self.holds(&found.ty, &signature) {
            let message = format!(
                "this lambda reads `{name}`, which holds a `{wanted}`, so a `{wanted}` would have to hold itself"
            );
            self.error(message, span);
            return Some(Type::Unknown);
        }

        let lifting = self.lifting.as_mut()?;

        if !lifting.captures.iter().any(|(kept, _)| kept == name) {
            lifting.captures.push((name.to_string(), found.ty.clone()));
        }

        self.note(id, Meaning::Local);
        self.note_local(name, &found.ty, span, found.defined);

        Some(found.ty)
    }

    /// Whether `ty` is or holds a value of `signature`.
    fn holds(&self, ty: &Type, signature: &Resolved) -> bool {
        if *ty == Type::Signature(signature.clone()) {
            return true;
        }

        let mut seen = HashSet::new();

        (self.checker.signature_inside(ty, &mut seen)).is_some_and(|(held, _)| held == *signature)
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

        self.check_operation_signature_call(signature, span);

        self.note(Some(id), Meaning::CallValue(signature.clone()));

        result
    }

    /// A named signature written in a service can hold operations, so only
    /// an operation or the domain can call through one.
    pub(super) fn check_operation_signature_call(&mut self, signature: &Resolved, span: Span) {
        if split_name(&signature.name).is_none() || matches!(self.kind, BodyKind::Service) {
            return;
        }

        let message = format!(
            "a `{}` is written in a service, so it can hold operations, and only a service operation or the domain can call one",
            signature.name
        );

        self.error(message, span);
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
