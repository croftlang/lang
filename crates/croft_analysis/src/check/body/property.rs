//! The properties of built-in and declared types: `text.length`, `room.player`, `event.source`.

use croft_syntax::ast::Identifier;

use super::no_field::FieldUse;
use super::BodyChecker;
use crate::facts::MemberKind;
use crate::symbols::{name_parts, SymbolKind};
use crate::types::Type;

impl<'c, 'a> BodyChecker<'c, 'a> {
    /// `text.length`, `enemies.is_empty`, `room.player`, `event.source`.
    pub(super) fn property(&mut self, ty: &Type, field: &Identifier) -> Type {
        let name = field.name.as_str();

        let found = match (ty, name) {
            (Type::Unknown, _) => Some(Type::Unknown),
            (Type::String | Type::Bytes | Type::List(_), "length") => Some(Type::Int),
            (Type::String | Type::Bytes | Type::List(_), "is_empty") => Some(Type::Bool),
            (Type::List(item), "first" | "last") => Some(Type::option((**item).clone())),
            (Type::Map(..) | Type::Set(_), "length") => Some(Type::Int),
            (Type::Map(..) | Type::Set(_), "is_empty") => Some(Type::Bool),
            (Type::Set(item), "items") => Some(Type::list((**item).clone())),
            (Type::Map(key, _), "keys") => Some(Type::list((**key).clone())),
            (Type::Map(_, value), "values") => Some(Type::list((**value).clone())),
            (Type::Option(_), "is_some" | "is_none") => Some(Type::Bool),
            (Type::Result(..), "is_ok" | "is_err") => Some(Type::Bool),
            (Type::Named(named), "source") if named.kind == SymbolKind::Event => {
                let aggregate = name_parts(&named.name)[0];
                let aggregate = self.checker.lookup(&named.context, aggregate);
                aggregate.map(|aggregate| self.checker.identity_of(&aggregate))
            }
            (Type::Named(named), _) => self.checker.field_type(named, name),
            _ => None,
        };

        let Some(found) = found else {
            self.error(self.no_field(ty, name, FieldUse::Read), field.span);
            return Type::Unknown;
        };

        let defined = self.field_span(ty, name);
        self.note_member(field, ty, &found, MemberKind::Field, defined);

        found
    }
}
