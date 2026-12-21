//! Single-value types: a type of its own around one value, such as
//! `value Score: Int where Range(0, 999_999)`.

use super::Checker;
use crate::symbols::SymbolKind;
use crate::types::Type;

impl<'a> Checker<'a> {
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
