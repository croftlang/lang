//! Which calls give back only what their result's constraints allow, so
//! the values they can give back are known from them. `croft check` reads
//! them to work out what a `match` on a call, or on a `let` given one, must
//! handle, and code generation reads them to pick a call's C type. Both ask
//! here, so they always agree on which calls keep to their `Range`.

use croft_syntax::ast::{ConstraintUse, FunctionDecl};

use super::Checker;
use crate::standard::CONSOLE_CONTEXT;
use crate::symbols::SymbolKind;
use crate::types::Resolved;

impl<'a> Checker<'a> {
    /// The declaration of `function` when a call to it gives back only what
    /// its result's constraints allow: a function, translation or service
    /// operation with a body checks its result against them wherever it
    /// gives one back. Generic functions are left out, since their
    /// constraints are read in each instance's own types.
    pub(crate) fn checked_result(&self, function: &Resolved) -> Option<&'a FunctionDecl> {
        let gives_back = matches!(
            function.kind,
            SymbolKind::Function | SymbolKind::Translation | SymbolKind::Operation
        );

        if !gives_back {
            return None;
        }

        let decl = self.function_decl(function)?;

        if decl.body.is_none() || !decl.type_parameters.is_empty() {
            return None;
        }

        Some(decl)
    }

    /// The constraints on the result of the operation `operation` of
    /// `port`, when every call keeps to them: the adapter bound to the port
    /// checks its result against them before giving it back. The operations
    /// of `Std.Console`, which the runtime gives every target, are left out.
    pub(crate) fn operation_result_constraints(
        &self,
        port: &Resolved,
        operation: &str,
    ) -> Option<&'a [ConstraintUse]> {
        if port.kind != SymbolKind::Port || port.context == CONSOLE_CONTEXT {
            return None;
        }

        let operations = self.operations_of(port);
        let found = (operations.into_iter()).find(|found| found.name == operation)?;

        Some(found.result_constraints)
    }
}
