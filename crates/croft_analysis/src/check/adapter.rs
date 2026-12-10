//! Adapters: one port's operations, written for one target.

use croft_syntax::ast::{AdapterDecl, FunctionDecl, TypeExpr};

use super::operations::Operation;
use super::{Checker, Scope};
use crate::symbols::SymbolKind;
use crate::types::Type;

impl<'a> Checker<'a> {
    /// An adapter provides every operation of its port, and nothing else.
    /// An adapter split across files is checked as one, once its parts agree
    /// on the port.
    pub(super) fn check_adapter(&mut self, scope: &Scope<'a>, adapter: &AdapterDecl) {
        let before = self.errors.len();
        self.check_adapter_parts(scope, adapter);

        // Its operations would be checked against the wrong port, so its
        // bodies aren't checked either.
        if self.errors.len() > before {
            self.note_faulty(scope.context, &adapter.name.name, before);
            return;
        }

        self.check_fields(scope, &adapter.fields);

        for field in adapter.fields.iter().filter(|f| f.value.is_none()) {
            let message = format!(
                "adapter field `{}` needs a starting value: `{}: ... = ...`",
                field.name.name, field.name.name
            );

            self.error(message, field.name.span);
        }

        let kinds = [SymbolKind::Port, SymbolKind::Repository];

        let Some(found) = self.expect_kind(scope, &adapter.port, &kinds, "a port or repository")
        else {
            return;
        };

        let expected = self.operations_of(&found);

        let noun = if found.kind == SymbolKind::Repository {
            "repository"
        } else {
            "port"
        };

        for (index, operation) in adapter.operations.iter().enumerate() {
            let earlier = &adapter.operations[..index];

            if earlier.iter().any(|op| op.name.name == operation.name.name) {
                let message = format!(
                    "operation `{}` is declared more than once",
                    operation.name.name
                );

                self.error(message, operation.name.span);
                continue;
            }

            match expected.iter().find(|op| op.name == operation.name.name) {
                Some(expected) => {
                    let before = self.errors.len();

                    self.check_adapter_operation(
                        scope,
                        operation,
                        expected,
                        &format!("{noun} `{}`", found.name),
                    );

                    // An operation whose own types are wrong isn't checked again in its body.
                    let name = format!("{}.{}", adapter.name.name, operation.name.name);
                    self.note_faulty(scope.context, &name, before);

                    // Its body is still checked: the port gives it every type.
                    self.check_no_contract(operation, noun, &found.name);
                }
                None => {
                    let message = format!(
                        "{noun} `{}` has no operation `{}`",
                        found.name, operation.name.name
                    );

                    self.error(message, operation.name.span);
                }
            }
        }

        for expected in &expected {
            if !adapter
                .operations
                .iter()
                .any(|op| op.name.name == expected.name)
            {
                let message = format!(
                    "adapter `{}` doesn't provide `{}` from {noun} `{}`",
                    adapter.name.name, expected.name, found.name
                );

                self.error(message, adapter.name.span);
            }
        }
    }

    /// Every part of a split adapter, `adapter FixedClock for Clock` at the
    /// top of each of its files, names the same port as the first part.
    fn check_adapter_parts(&mut self, scope: &Scope<'a>, adapter: &AdapterDecl) {
        let parts = (scope.context.adapter_parts.iter())
            .filter(|p| p.name.name == adapter.name.name && p.name.span != adapter.name.span);
        let port = adapter.port.text();

        for part in parts {
            if part.port.text() == port {
                // Each later header line names the port again, so editors show it there too.
                self.resolve(scope, &part.port);
                continue;
            }

            let (place, every) = if part.name.span.source == adapter.name.span.source {
                ("earlier in this file", "part")
            } else {
                ("in another file", "file")
            };

            let message = format!(
                "`{name}` is an adapter for `{port}` {place}, but this part is for `{other}`: \
                 write `adapter {name} for {port}` in every {every}",
                name = adapter.name.name,
                other = part.port.text(),
            );

            self.error(message, part.port.span());
        }
    }

    /// An adapter operation takes as many parameters as the port's operation,
    /// `expected`, and has a body. It may leave its types out, taking the
    /// port's, but a type it writes must be one its own context can name, and
    /// the same as the port's.
    fn check_adapter_operation(
        &mut self,
        scope: &Scope<'a>,
        operation: &FunctionDecl,
        expected: &Operation,
        port: &str,
    ) {
        let name = &operation.name;
        let parameters = operation.parameters.as_deref().unwrap_or_default();
        let wanted = expected.parameters.len();

        if parameters.len() != wanted {
            let message = format!(
                "`{}` takes {} in {port}, found {}",
                name.name,
                crate::naming::counted(wanted, "parameter"),
                parameters.len()
            );

            self.error(message, name.span);
        }

        if operation.body.is_none() {
            self.error(format!("`{}` needs a body after `=`", name.name), name.span);
        }

        for (parameter, (_, wanted, _)) in parameters.iter().zip(&expected.parameters) {
            let Some(written) = parameter.types.first() else {
                continue;
            };

            if let Some(found) = self.written_type(scope, written, wanted) {
                let message = format!(
                    "`{}` is `{wanted}` in {port}, found `{found}`",
                    parameter.name.name
                );

                self.error(message, written.path.span());
            }
        }

        let Some(written) = &operation.return_type else {
            return;
        };

        if let Some(found) = self.written_type(scope, written, &expected.result) {
            let message = format!(
                "`{}` gives back `{}` in {port}, found `{found}`",
                name.name, expected.result
            );

            self.error(message, written.path.span());
        }
    }

    /// An adapter operation fills in its port's operation, so it has no
    /// contract block of its own: its constraints go on the port, where
    /// callers keep them, and only a service calls ports. A repository's
    /// operations take no contract lines, so those are for the caller to check.
    fn check_no_contract(&mut self, operation: &FunctionDecl, noun: &str, owner: &str) {
        let name = &operation.name.name;

        let put = |rule: String| {
            format!("an adapter operation can't have a contract block: put `{rule}` on `{name}` in {noun} `{owner}`")
        };

        for line in &operation.preconditions {
            let message = if noun == "repository" {
                format!(
                    "an adapter operation can't have a contract block, and repository `{owner}` can't have one either: check `{}` before calling `{name}`",
                    line.text()
                )
            } else {
                put(line.text())
            };

            self.error(message, line.span);
        }

        for parameter in operation.parameters.iter().flatten() {
            for again in &parameter.named_in_contract {
                let at = (again.span.line, again.span.column);

                // The first constraint written after the name in the block.
                let Some(constraint) = (parameter.constraints.iter())
                    .find(|c| (c.name.span().line, c.name.span().column) > at)
                else {
                    continue;
                };

                let rule = format!("{} where {}", again.name, constraint.text());
                self.error(put(rule), again.span);
            }
        }

        if let Some(called) = operation.calls.first() {
            self.error("only a service can call ports", called.name.path.span());
        }
    }

    /// Checks a type an adapter operation writes, and gives it back when it
    /// isn't `wanted`. A type that can't be found is reported as that, not as
    /// a mismatch.
    fn written_type(
        &mut self,
        scope: &Scope<'a>,
        written: &TypeExpr,
        wanted: &Type,
    ) -> Option<Type> {
        let before = self.errors.len();
        self.check_type(scope, written, false);

        if self.errors.len() > before {
            return None;
        }

        let found = self.lower_type(scope, written);

        if found.is_unknown() || wanted.is_unknown() || found == *wanted {
            return None;
        }

        Some(found)
    }
}
