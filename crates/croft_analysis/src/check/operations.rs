//! What an adapter must provide: the operations of its port.

use croft_syntax::ast::{ConstraintUse, Expr, FunctionDecl, TypeExpr};

use super::{Checker, Resolved, Scope};
use crate::types::Type;

/// One operation an adapter provides, with its types worked out.
#[derive(Debug, Clone)]
pub struct Operation<'a> {
    pub name: String,
    pub parameters: Vec<(String, Type, &'a [ConstraintUse])>,
    /// Each parameter's type as written, in order, for the constraints its
    /// type arguments have.
    pub parameter_types: Vec<Option<&'a TypeExpr>>,
    pub result: Type,
    pub result_constraints: &'a [ConstraintUse],
    /// The result's type as written, when there is one.
    pub result_type: Option<&'a TypeExpr>,
    /// The lines of its contract, such as `low <= high`, which only a port's
    /// operations have.
    pub preconditions: &'a [Expr],
}

impl<'a> Checker<'a> {
    /// The operations an adapter for `port` provides.
    pub(crate) fn operations_of(&self, port: &Resolved) -> Vec<Operation<'a>> {
        let scope = self.scope_of(port);

        let Some(decl) = scope
            .context
            .ports
            .iter()
            .find(|p| p.name.name == port.name)
        else {
            return Vec::new();
        };

        self.declared_operations(scope, &decl.operations)
    }

    /// Operations as a port declares them.
    fn declared_operations(
        &self,
        scope: Scope<'a>,
        operations: &'a [FunctionDecl],
    ) -> Vec<Operation<'a>> {
        (operations.iter())
            .map(|operation| Operation {
                name: operation.name.name.clone(),
                parameters: (operation.parameters.iter().flatten())
                    .map(|p| {
                        let ty = self.parameter_type(&scope, p);
                        (p.name.name.clone(), ty, p.constraints.as_slice())
                    })
                    .collect(),
                parameter_types: (operation.parameters.iter().flatten())
                    .map(|p| p.types.first())
                    .collect(),
                result: (operation.return_type.as_ref())
                    .map_or(Type::Unit, |ty| self.lower_type(&scope, ty)),
                result_constraints: operation.return_constraints.as_slice(),
                result_type: operation.return_type.as_ref(),
                preconditions: operation.preconditions.as_slice(),
            })
            .collect()
    }
}
