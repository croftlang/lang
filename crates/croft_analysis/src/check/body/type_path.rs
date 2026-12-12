//! Names that stand for declarations: constants, errors and enum variants.

use croft_syntax::ast::{ExprId, Path};

use super::variant::ENUM_KINDS;
use super::BodyChecker;
use crate::facts::Meaning;
use crate::symbols::SymbolKind;
use crate::types::{Resolved, Type};

impl<'c, 'a> BodyChecker<'c, 'a> {
    /// A name that stands for a constant, an error or an enum variant.
    pub(super) fn type_path(
        &mut self,
        id: Option<ExprId>,
        path: &Path,
        expected: Option<&Type>,
    ) -> Option<Type> {
        let found = self.checker.resolve(&self.scope, path);

        match found.as_ref().map(|found| found.kind) {
            Some(SymbolKind::Const) => {
                let found = found.unwrap();
                let scope = self.checker.scope_of(&found);

                let constant = scope
                    .context
                    .consts
                    .iter()
                    .find(|c| c.name.name == found.name)?;

                let ty = self.checker.lower_type(&scope, &constant.ty);

                self.note(id, Meaning::Const(found));
                return Some(ty);
            }
            Some(SymbolKind::Error) => {
                let found = found.unwrap();

                if self
                    .checker
                    .fields_of(&found)
                    .is_some_and(|fields| !fields.is_empty())
                {
                    let message = format!(
                        "`{}` needs its fields: `{} {{ ... }}`",
                        path.text(),
                        path.text()
                    );

                    self.error(message, path.span());
                }

                self.note(id, Meaning::Error(found.clone()));
                return Some(Type::Named(found));
            }
            Some(SymbolKind::Function | SymbolKind::Translation | SymbolKind::Operation) => {
                let found = found.unwrap();
                let span = path.span();

                return Some(self.function_value(id, found, &path.text(), span, expected));
            }
            Some(kind) => {
                let message = match self.how_to_make(found.as_ref().unwrap()) {
                    Some(made) => format!(
                        "`{}` is a type, not a value: make one with {made}",
                        path.text()
                    ),
                    None => format!("`{}` is {}, not a value", path.text(), kind.describe()),
                };

                self.error(message, path.span());
                return Some(Type::Unknown);
            }
            None => {}
        }

        let (ty, variant) = self.find_variant(path, expected)?;

        if !variant.fields.is_empty() {
            let message = format!(
                "`{}` needs its fields: `{}(...)`",
                variant.name,
                path.text()
            );

            self.error(message, path.span());
        }

        if let Type::Named(owner) = &ty {
            self.note(
                id,
                Meaning::Variant(owner.clone(), variant.name.clone(), variant.error.clone()),
            );
        }

        Some(ty)
    }

    /// How a new value of a type is written, for messages: `Day(...)` for a
    /// single-value type, `Position { ... }` for a value or entity. None for
    /// anything else, which isn't made by writing its name.
    pub(super) fn how_to_make(&self, found: &Resolved) -> Option<String> {
        let name = &found.name;

        match found.kind {
            SymbolKind::Value
                if self
                    .checker
                    .single_value_inner(&Type::Named(found.clone()))
                    .is_some() =>
            {
                Some(format!("`{name}(...)`"))
            }
            SymbolKind::Value | SymbolKind::Entity => Some(format!("`{name} {{ ... }}`")),
            _ => None,
        }
    }

    /// Reports a path that names nothing: `GameError.Missing` when the enum
    /// is found but has no such variant, `Nowhere.Missing` otherwise.
    pub(super) fn report_unknown_path(&mut self, path: &Path) {
        let owner = Path {
            segments: path.segments[..path.segments.len() - 1].to_vec(),
        };

        let found = if owner.segments.is_empty() {
            None
        } else {
            self.checker.resolve(&self.scope, &owner)
        };

        if let Some(message) = self.checker.wrong_context_message(&path.text()) {
            self.error(message, path.span());
            return;
        }

        let message = match found {
            Some(found) if ENUM_KINDS.contains(&found.kind) => {
                format!("`{}` has no variant `{}`", owner.text(), path.last().name)
            }
            _ => format!("can't find `{}` here", path.text()),
        };

        self.error(message, path.span());
    }

    /// Records what an expression refers to, when it is one.
    pub(super) fn note(&mut self, id: Option<ExprId>, meaning: Meaning) {
        if let Some(id) = id {
            self.checker.record(id, meaning);
        }
    }
}
