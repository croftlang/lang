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
        let same_count = parameters.len() == wanted;

        if !same_count {
            let message = format!(
                "adapter `{}` takes {}, but {port} takes {}: give it the same parameters as \
                 the port",
                name.name,
                crate::naming::counted(parameters.len(), "parameter"),
                wanted
            );

            self.error(message, name.span);
        }

        if operation.body.is_none() {
            self.error(
                format!("`{}` needs a body in braces after its signature", name.name),
                name.span,
            );
        }

        for (index, parameter) in parameters.iter().enumerate() {
            let Some(written) = parameter.types.first() else {
                continue;
            };

            // With as many parameters as the port, each is compared with the
            // port's in its place. Otherwise the places don't line up, so
            // each is compared with the port's of the same name, if any.
            let paired = match same_count {
                true => expected.parameters.get(index),
                false => (expected.parameters.iter())
                    .find(|(port_name, ..)| *port_name == parameter.name.name),
            };

            let Some((_, wanted, _)) = paired else {
                self.check_type(scope, written, false);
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
