//! Signatures with a name of their own: `signature Handler(request:
//! Request): Response`. A value of one holds a function, which fits it when
//! its parameters and result are the same types, with the same constraints.
//! One written outside a service is pure, and holds only functions and
//! lambdas. One written in a service, `Kernel.Handler`, calls its service's
//! ports or fewer, and holds operations too: one of the same service fits
//! when it calls no port the signature doesn't list, and one of another
//! service fits whatever it calls. A function can't be
//! saved, compared or sent between tasks, so nothing that holds one can be
//! a field of an aggregate, entity, event or error, a map's key, a set's
//! item or a channel's message.

use std::collections::{BTreeSet, HashSet};

use croft_syntax::ast::{Field, FunctionDecl, Parameter};

use super::constraints::ConstraintPlace;
use super::{Checker, Scope};
use crate::symbols::{split_name, SymbolKind};
use crate::types::{Resolved, Type};

impl<'a> Checker<'a> {
    /// Checks a signature's parameters, result and ports. It has no contract
    /// lines, which belong to each function that fits it, and it can't take
    /// a type that holds a value of itself, since C has to write one of the
    /// two first.
    pub(super) fn check_signature(&mut self, scope: &Scope<'a>, signature: &FunctionDecl) {
        let name = &signature.name.name;
        let parameters = signature.parameters.as_deref().unwrap_or(&[]);

        self.check_parameters_taking_next(
            scope,
            parameters,
            false,
            ConstraintPlace::Parameter,
            true,
        );

        let chained = parameters.last().is_some_and(super::types::is_next);

        match scope.service {
            Some(service) => self.check_signature_calls(scope, service, signature),
            None => {
                if let Some(called) = signature.calls.first() {
                    let message = format!(
                        "`{name}` is written outside a service, so it's pure and can't call ports: write it in the service whose ports it calls"
                    );
                    self.error(message, called.name.path.span());
                }
            }
        }

        if chained {
            self.check_chain_matches_end(scope, signature);
        }

        if let Some(ty) = &signature.return_type {
            self.check_type(scope, ty, false);
            let place = ConstraintPlace::Result;
            self.check_constraints(scope, &signature.return_constraints, Some(ty), place);
        }

        if let Some(line) = signature.preconditions.first() {
            let message = format!(
                "a named signature has no contract lines: write `{}` on each function that fits `{name}` instead",
                line.text()
            );

            self.error(message, line.span);
        }

        let mut listed = BTreeSet::new();

        for called in &signature.calls {
            self.check_called(scope, called);

            let local = called.name.local_name();

            if !listed.insert(local.clone()) {
                let message = format!("`{local}` is already in `calls`");
                self.error(message, called.name.path.span());
            }
        }

        let Some(found) = self.lookup(&scope.context.name.name, name) else {
            return;
        };

        let written = (parameters.iter())
            .map(|p| (self.parameter_type(scope, p), p.name.span))
            .chain(
                (signature.return_type.iter())
                    .map(|ty| (self.lower_type(scope, ty), ty.path.span())),
            );

        for (ty, span) in written.collect::<Vec<_>>() {
            let mut seen = HashSet::new();

            if let Some((held, Some(place))) = self.signature_inside(&ty, &mut seen) {
                if held == found {
                    let message = format!(
                        "named signature `{name}` takes `{ty}`, which holds a `{name}` in `{place}`, so neither can be written first: give `{name}` what it needs from `{ty}` instead"
                    );

                    self.error(message, span);
                }
            }
        }
    }

    /// A named signature written in a service calls the ports its service
    /// lists, or fewer: one it lists itself must be one the service lists,
    /// as an operation's must.
    fn check_signature_calls(
        &mut self,
        scope: &Scope<'a>,
        service: &str,
        signature: &FunctionDecl,
    ) {
        let local =
            split_name(&signature.name.name).map_or(signature.name.name.as_str(), |(_, l)| l);

        // The part of the service the signature is written in, whose
        // `calls` it can narrow.
        let Some(part) = (scope.context.services.iter()).find(|part| {
            part.name.name == service && part.signatures.iter().any(|s| s.name.name == local)
        }) else {
            return;
        };

        let own = (part.signatures.iter()).find(|s| s.name.name == local);

        if own.is_none_or(|own| own.calls.is_empty()) {
            return;
        }

        let shared: Vec<Resolved> = (part.calls.iter())
            .filter_map(|called| self.find_called(scope, called))
            .collect();

        for called in &signature.calls {
            let Some(found) = self.find_called(scope, called) else {
                continue;
            };

            if !part.calls.is_empty() && !shared.contains(&found) {
                let message = format!(
                    "`{local}` calls `{}`, which `{service}` doesn't list in its `calls`",
                    called.name.path.text()
                );
                self.error(message, called.name.path.span());
            }
        }
    }

    /// A named signature that runs as a chain takes what its end takes,
    /// with the same constraints, then its `Next`, and gives back the same,
    /// so `run` can hand its arguments to each function and to the end, and
    /// the end's answer back up the chain.
    fn check_chain_matches_end(&mut self, scope: &Scope<'a>, signature: &FunctionDecl) {
        let name = &signature.name.name;
        let parameters = signature.parameters.as_deref().unwrap_or(&[]);

        let Some((next, before)) = parameters.split_last() else {
            return;
        };

        let Type::Next(Some(end)) = self.parameter_type(scope, next) else {
            return;
        };

        let Some(end_decl) = self.signature_decl(&end) else {
            return;
        };

        let end_scope = self.scope_of(&end);
        let theirs = end_decl.parameters.as_deref().unwrap_or(&[]);
        let wanted = &end.name;

        let same_parameters = before.len() == theirs.len()
            && before.iter().zip(theirs).all(|(ours, theirs)| {
                self.parameter_type(scope, ours) == self.parameter_type(&end_scope, theirs)
                    && constraints_of(ours) == constraints_of(theirs)
            });

        let result = |decl: &FunctionDecl, scope: &Scope| {
            let ty = (decl.return_type.as_ref()).map_or(Type::Unit, |t| self.lower_type(scope, t));
            let mut constraints: Vec<String> =
                decl.return_constraints.iter().map(|c| c.text()).collect();

            if let Some(written) = &decl.return_type {
                type_argument_constraints(written, &mut constraints);
            }

            (ty, constraints)
        };

        let same_result = result(signature, scope) == result(end_decl, &end_scope);

        if same_parameters && same_result {
            return;
        }

        let message = format!(
            "`{name}` runs as a chain that ends with `{wanted}`, so before its `Next` it takes what a `{wanted}` takes, and it gives back what a `{wanted}` does"
        );
        self.error(message, signature.name.span);
    }

    /// The declaration of a signature.
    pub(super) fn signature_decl(&self, signature: &Resolved) -> Option<&'a FunctionDecl> {
        let context = self.program.contexts.get(&signature.context)?;

        (context.signatures.iter()).find(|s| s.name.name == signature.name)
    }

    /// A signature's parameters, each with its name and type, and its result.
    pub(super) fn signature_parts(&self, signature: &Resolved) -> (Vec<(String, Type)>, Type) {
        let Some(decl) = self.signature_decl(signature) else {
            return (Vec::new(), Type::Unknown);
        };

        let scope = self.scope_of(signature);

        let parameters = (decl.parameters.iter().flatten())
            .map(|p| (p.name.name.clone(), self.parameter_type(&scope, p)))
            .collect();

        let result =
            (decl.return_type.as_ref()).map_or(Type::Unit, |ty| self.lower_type(&scope, ty));

        (parameters, result)
    }

    /// The ports a signature lists in its `calls`.
    pub(super) fn signature_ports(&self, signature: &Resolved) -> Vec<Resolved> {
        let Some(decl) = self.signature_decl(signature) else {
            return Vec::new();
        };

        let scope = self.scope_of(signature);

        (decl.calls.iter())
            .filter_map(|called| self.find_called(&scope, called))
            .collect()
    }

    /// Why `function` doesn't fit `signature`, or `None` when it does: its
    /// parameters and result must be the same types with the same
    /// constraints, since a call through the signature passes them as the
    /// signature has them, and it may call only ports the signature lists.
    /// An operation fits only a signature that lists ports, which only
    /// services can call through.
    pub(super) fn misfit(&self, function: &Resolved, signature: &Resolved) -> Option<String> {
        let wanted = signature.name.as_str();
        let decl = self.function_decl(function)?;
        let signature_decl = self.signature_decl(signature)?;

        if !decl.type_parameters.is_empty() {
            return Some(format!(
                "it's generic, and a named signature can't hold a generic function yet: write a function for the types `{wanted}` takes"
            ));
        }

        let theirs = decl.parameters.as_deref().unwrap_or(&[]);
        let ours = signature_decl.parameters.as_deref().unwrap_or(&[]);

        if theirs.len() != ours.len() {
            return Some(format!(
                "it takes {}, and a `{wanted}` takes {}",
                crate::naming::counted(theirs.len(), "parameter"),
                ours.len()
            ));
        }

        let function_scope = self.scope_of(function);
        let signature_scope = self.scope_of(signature);

        for (their, our) in theirs.iter().zip(ours) {
            let same_type = self.parameter_type(&function_scope, their)
                == self.parameter_type(&signature_scope, our);

            if !same_type || constraints_of(their) != constraints_of(our) {
                return Some(format!(
                    "its parameter `{}` is `{}`, and a `{wanted}`'s `{}` is `{}`",
                    their.name.name,
                    parameter_text(their),
                    our.name.name,
                    parameter_text(our)
                ));
            }
        }

        let result = |decl: &FunctionDecl, scope: &Scope| {
            let ty = (decl.return_type.as_ref()).map_or(Type::Unit, |t| self.lower_type(scope, t));
            let constraints: Vec<String> =
                decl.return_constraints.iter().map(|c| c.text()).collect();

            let text = match &decl.return_type {
                Some(written) if constraints.is_empty() => written.text(),
                Some(written) => format!("{} where {}", written.text(), constraints.join(", ")),
                None => "Unit".to_string(),
            };

            let mut kept = constraints;

            if let Some(written) = &decl.return_type {
                type_argument_constraints(written, &mut kept);
            }

            (ty, text, kept)
        };

        let (their_result, their_text, their_kept) = result(decl, &function_scope);
        let (our_result, our_text, our_kept) = result(signature_decl, &signature_scope);

        if their_result != our_result || their_kept != our_kept {
            return Some(format!(
                "it gives back `{their_text}`, and a `{wanted}` gives back `{our_text}`"
            ));
        }

        let in_service = split_name(&signature.name).map(|(service, _)| service);

        if function.kind != SymbolKind::Operation {
            return None;
        }

        let Some(service) = in_service else {
            return Some(format!(
                "it's a service operation, and `{wanted}` is written outside a service, so it's pure and holds only functions: write `{wanted}` in a service, or make `{}` a function",
                function.name.split('.').next_back().unwrap_or(&function.name)
            ));
        };

        // An operation of another service calls its own ports, as a call
        // to another service never adds its ports to the caller's.
        let same_service = function.context == signature.context
            && split_name(&function.name).is_some_and(|(theirs, _)| theirs == service);

        if !same_service {
            return None;
        }

        let listed = self.signature_ports(signature);

        for called in &decl.calls {
            let found = self.find_called(&function_scope, called)?;

            if !listed.contains(&found) {
                return Some(format!(
                    "it calls `{}`, which `{wanted}` doesn't list in its `calls`",
                    called.name.path.text()
                ));
            }
        }

        None
    }

    /// The declaration of a function, translation or operation.
    pub(super) fn function_decl(&self, function: &Resolved) -> Option<&'a FunctionDecl> {
        let context = self.program.contexts.get(&function.context)?;

        (context.functions.iter()).find(|f| f.name.name == function.name)
    }

    /// The first signature a value of `ty` holds, with the field of a
    /// declaration it's in, such as `Route.handler`, when it isn't `ty`
    /// itself or straight inside a list, set, map, option or result. `seen`
    /// keeps a declaration that holds itself from being followed twice.
    pub(super) fn signature_inside(
        &self,
        ty: &Type,
        seen: &mut HashSet<Resolved>,
    ) -> Option<(Resolved, Option<String>)> {
        match ty {
            Type::Signature(signature) => Some((signature.clone(), None)),
            Type::List(item) | Type::SizedList(item, _) | Type::Set(item) | Type::Option(item) => {
                self.signature_inside(item, seen)
            }
            Type::Map(key, value) | Type::Result(key, value) => {
                (self.signature_inside(key, seen)).or_else(|| self.signature_inside(value, seen))
            }
            Type::Errors(members) => (members.iter()).find_map(|m| self.signature_inside(m, seen)),
            Type::Named(named) if seen.insert(named.clone()) => {
                for (place, field_type) in self.named_fields(named) {
                    if let Some((signature, inside)) = self.signature_inside(&field_type, seen) {
                        return Some((signature, inside.or(Some(place))));
                    }
                }

                None
            }
            _ => None,
        }
    }

    /// The signature a value of `ty` holds, for messages: `holds a
    /// `Handler`` or `holds a `Handler` in `Route.handler``.
    pub(super) fn holds_signature(&self, ty: &Type) -> Option<String> {
        if matches!(ty, Type::Signature(_)) {
            return Some("is a named signature".to_string());
        }

        let (signature, place) = self.signature_inside(ty, &mut HashSet::new())?;

        Some(match place {
            Some(place) => format!("holds a `{}` in `{place}`", signature.name),
            None => format!("holds a `{}`", signature.name),
        })
    }

    /// Reports each of `fields` that holds a signature, at the field: they
    /// belong to `owner`, such as "aggregate `Voyage`", which is saved,
    /// raised or failed with, and a function can't be.
    pub(super) fn check_no_signature_fields(
        &mut self,
        scope: &Scope<'a>,
        owner: &str,
        fields: &[Field],
    ) {
        for field in fields {
            let ty = self.lower_type(scope, &field.ty);

            if let Some(holds) = self.holds_signature(&ty) {
                let message = format!(
                    "field `{}` {holds}, so it can't be in {owner}: only values, enum variants, parameters, `let`s, lists and constants can hold a function",
                    field.name.name
                );

                self.error(message, field.name.span);
            }
        }
    }

    /// A map's key and a set's item are compared, so neither can hold a
    /// function.
    pub(super) fn check_compared_parts(&mut self, ty: &Type, span: croft_syntax::Span) {
        let (part, parts, held) = match ty {
            Type::Map(key, _) => ("a map's key", "a map's keys", key),
            Type::Set(item) => ("a set's item", "a set's items", item),
            _ => return,
        };

        if let Some(holds) = self.holds_signature(held) {
            let message = format!(
                "{part} can't be `{held}`, which {holds}: {parts} are compared, and a function can't be"
            );

            self.error(message, span);
        }
    }
}

/// A parameter's constraints, and those of its type's arguments, as
/// written. Two parameters of the same type, however each names it, are
/// passed the same way when these are the same.
fn constraints_of(parameter: &Parameter) -> Vec<String> {
    let mut found: Vec<String> = parameter.constraints.iter().map(|c| c.text()).collect();

    for ty in &parameter.types {
        type_argument_constraints(ty, &mut found);
    }

    found
}

/// Adds the constraints of `ty`'s type arguments, however deep, as written.
fn type_argument_constraints(ty: &croft_syntax::ast::TypeExpr, out: &mut Vec<String>) {
    out.extend(ty.constraint.iter().map(|c| c.text()));

    for argument in &ty.arguments {
        type_argument_constraints(argument, out);
    }
}

/// A parameter's type and constraints as written: `String where Length(0, 8)`.
fn parameter_text(parameter: &Parameter) -> String {
    let types: Vec<String> = parameter.types.iter().map(|t| t.text()).collect();
    let constraints: Vec<String> = parameter.constraints.iter().map(|c| c.text()).collect();

    if constraints.is_empty() {
        return types.join(" | ");
    }

    format!("{} where {}", types.join(" | "), constraints.join(", "))
}
