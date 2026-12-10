//! Identities: the types that tell entities and aggregates apart.

use croft_syntax::ast::ConstraintUse;

use super::{Checker, Resolved};
use crate::symbols::SymbolKind;
use crate::types::Type;

impl<'a> Checker<'a> {
    /// Whether a type is an identity built on `Int`, such as `RoomId`.
    pub(super) fn is_int_identity(&self, ty: &Type) -> bool {
        let Some(named) = ty.named(&[SymbolKind::Identity]) else {
            return false;
        };

        let identities = &self.program.contexts[&named.context].identities;

        identities
            .iter()
            .any(|i| i.name.name == named.name && i.ty.path.text() == "Int")
    }

    /// The type of an aggregate's identity field, such as `RoomId` for `Room`.
    pub(super) fn identity_of(&self, aggregate: &Resolved) -> Type {
        let fields = self.fields_of(aggregate).unwrap_or(&[]);

        let Some(identity) = fields.iter().find(|field| field.is_identity) else {
            return Type::Unknown;
        };

        self.lower_type(&self.scope_of(aggregate), &identity.ty)
    }

    /// The whole number an identity built on `Int` holds, as `Int`, and its
    /// constraints. Only those can be made from a number or read with
    /// `.value`: the C keeps every identity as a whole number.
    pub(crate) fn identity_inner(&self, named: &Resolved) -> Option<(Type, &'a [ConstraintUse])> {
        let scope = self.scope_of(named);

        let identity = (scope.context.identities.iter())
            .find(|i| i.name.name == named.name && i.ty.path.text() == "Int")?;

        Some((
            self.lower_type(&scope, &identity.ty),
            identity.constraints.as_slice(),
        ))
    }

    /// The type a single-value type holds, such as `Int` for
    /// `value Score: Int where Range(0, 999_999)`.
    pub(crate) fn single_value_inner(&self, ty: &Type) -> Option<Type> {
        let named = ty.named(&[SymbolKind::Value])?;
        let scope = self.scope_of(named);

        let value = scope
            .context
            .values
            .iter()
            .find(|v| v.name.name == named.name)?;

        let field = value.fields.first().filter(|_| value.single)?;

        Some(self.lower_type(&scope, &field.ty))
    }
}
