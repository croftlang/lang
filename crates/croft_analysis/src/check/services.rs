//! Services: the `calls` a file's part of a service lists for its
//! operations, and the ports an operation reaches through the other
//! operations of its service.

use croft_syntax::ast::FunctionDecl;
use croft_syntax::Span;

use super::{Checker, Scope};
use crate::facts::Reference;
use crate::program::Context;
use crate::symbols::{last_part, split_name, SymbolKind};
use crate::types::Resolved;

impl<'a> Checker<'a> {
    /// Each name in a service's `export` is one of its operations or named
    /// signatures, listed once across every part of the service. Editors show and go to the
    /// operation each name exports.
    pub(super) fn check_service_exports(&mut self, context: &'a Context) {
        let mut seen: Vec<(&str, &str)> = Vec::new();

        for part in &context.services {
            let service = part.name.name.as_str();

            for name in &part.exports {
                let full = format!("{service}.{}", name.name);

                let Some(target) = (self.lookup(&context.name.name, &full)).filter(|found| {
                    matches!(found.kind, SymbolKind::Operation | SymbolKind::Signature)
                }) else {
                    let message = format!(
                        "can't export `{}`: `{service}` has no operation or named signature called `{}`",
                        name.name, name.name
                    );

                    self.error(message, name.span);
                    continue;
                };

                if seen.contains(&(service, name.name.as_str())) {
                    let message = format!("`{}` is already in `{service}`'s `export`", name.name);

                    self.error(message, name.span);
                    continue;
                }

                seen.push((service, name.name.as_str()));

                self.references.get_mut().push(Reference {
                    span: name.span,
                    name: name.name.clone(),
                    target,
                });
            }
        }
    }

    /// An operation that lists its own `calls` in a part that lists `calls`
    /// too may only narrow them. A part's `calls` that no operation takes
    /// are still checked, since nothing else would check them.
    pub(super) fn check_services(&mut self, context: &'a Context) {
        for part in context
            .services
            .iter()
            .filter(|part| !part.calls.is_empty())
        {
            let scope = Scope {
                context,
                aggregate: None,
                service: Some(&part.name.name),
                arguments: &[],
                instance: None,
            };

            if part.operations.iter().all(|op| !op.calls.is_empty()) {
                for called in &part.calls {
                    self.check_called(&scope, called);
                }
            }

            let shared: Vec<Resolved> = (part.calls.iter())
                .filter_map(|called| self.find_called(&scope, called))
                .collect();

            for operation in &part.operations {
                for called in &operation.calls {
                    let Some(found) = self.find_called(&scope, called) else {
                        continue;
                    };

                    if shared.contains(&found) {
                        continue;
                    }

                    let message = format!(
                        "`{}` calls `{}`, which `{}` doesn't list in its `calls`",
                        operation.name.name,
                        called.name.path.text(),
                        part.name.name
                    );

                    self.error(message, called.name.path.span());
                }
            }
        }
    }

    /// An operation that calls another operation of its own service lists
    /// every port that one calls, so its `calls` say everything it can reach.
    /// `references` are the names resolved in its body.
    pub(super) fn check_sibling_calls(
        &mut self,
        scope: Scope<'a>,
        function: &FunctionDecl,
        references: &[Reference],
    ) {
        let Some((service, _)) = split_name(&function.name.name) else {
            return;
        };

        let own: Vec<Resolved> = (function.calls.iter())
            .filter_map(|called| self.find_called(&scope, called))
            .collect();

        let mut reported: Vec<(Span, Resolved)> = Vec::new();

        for reference in references {
            let target = &reference.target;

            let is_sibling = target.kind == SymbolKind::Operation
                && target.context == scope.context.name.name
                && target.name != function.name.name
                && split_name(&target.name).is_some_and(|(owner, _)| owner == service);

            if !is_sibling {
                continue;
            }

            let Some(callee) =
                (scope.context.functions.iter()).find(|f| f.name.name == target.name)
            else {
                continue;
            };

            for called in &callee.calls {
                let Some(port) = self.find_called(&scope, called) else {
                    continue;
                };

                if own.contains(&port) || reported.contains(&(reference.span, port.clone())) {
                    continue;
                }

                let message = format!(
                    "`{}` calls `{}`, which calls `{}`: add `{}` to `{}`'s `calls`",
                    last_part(&function.name.name),
                    last_part(&target.name),
                    port.name,
                    port.name,
                    last_part(&function.name.name)
                );

                self.error(message, reference.span);
                reported.push((reference.span, port));
            }
        }
    }
}
