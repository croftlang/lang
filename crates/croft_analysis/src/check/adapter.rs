//! Adapters: one port's operations, written for one target.

use croft_syntax::ast::{AdapterDecl, FunctionDecl, TypeExpr};

use super::operations::Operation;
use super::{Checker, Scope};
use crate::symbols::SymbolKind;
use crate::types::Type;

impl<'a> Checker<'a> {
    /// An adapter fills the port function its `@adapter(...)` names, with
    /// the same parameters and result.
    pub(super) fn check_adapter(&mut self, scope: &Scope<'a>, adapter: &AdapterDecl) {
        let kinds = [SymbolKind::Port];

        let Some(found) = self.expect_kind(scope, &adapter.port, &kinds, "a port") else {
            return;
        };

        let expected = self.operations_of(&found);
        let port = format!("port function `{}.{}`", found.context, found.name);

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

                    self.check_adapter_operation(scope, operation, expected, &port);

                    // An operation whose own types are wrong isn't checked again in its body.
                    let name = format!("{}.{}", adapter.name.name, operation.name.name);
                    self.note_faulty(scope.context, &name, before);

                    // Its body is still checked: the port gives it every type.
                    self.check_no_contract(operation, &port);
                }
                None => {
                    let message = format!(
                        "port `{}` has no operation `{}`",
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
                    "adapter `{}` doesn't provide `{}` from port `{}`",
                    adapter.name.name, expected.name, found.name
                );

                self.error(message, adapter.name.span);
            }
        }
    }

    /// An adapter takes as many parameters as the port function it fills,
    /// `expected`, and has a body. Each type it writes must be one its own
    /// module can name, and the same as the port's.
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

    /// An adapter fills in a port function, so it has no contract block of
    /// its own: its constraints go on the port function, `port`, where
    /// callers keep them.
    fn check_no_contract(&mut self, operation: &FunctionDecl, port: &str) {
        let put = |rule: String| {
            format!("an adapter can't have a contract block: put `{rule}` on {port}")
        };

        for line in &operation.preconditions {
            self.error(put(line.text()), line.span);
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
