//! What the model says about types: their variants and errors, and every declaration of a kind.

use super::model::{Model, VariantInfo};
use crate::symbols::SymbolKind;
use crate::types::{Resolved, Type};

impl<'a> Model<'a> {
    /// The variants of an enum or error set, with their fields' types.
    pub fn variants(&self, named: &Resolved) -> Vec<VariantInfo> {
        let variants = self.checker.variants_of(named);

        variants
            .into_iter()
            .map(|variant| VariantInfo {
                fields: (variant.fields.iter())
                    .map(|f| {
                        (
                            f.name.name.clone(),
                            self.checker.lower_type(&variant.scope, &f.ty),
                        )
                    })
                    .collect(),
                name: variant.name,
                error: variant.error,
                declared_in: variant.declared_in,
            })
            .collect()
    }

    /// Whether values of this type are errors, which share one C type.
    pub fn is_error(&self, ty: &Type) -> bool {
        match ty {
            Type::Errors(_) => true,
            Type::Named(named) => self.checker.is_error_type(named),
            _ => false,
        }
    }

    /// The errors a type stands for: an error is itself, `Room.Error` is every
    /// error of `Room`, and an enum is every error it includes.
    pub fn error_members(&self, named: &Resolved) -> Vec<Resolved> {
        self.checker.error_members(named)
    }

    /// What the enum `named` names in its `include` lines, leaving out any
    /// that lead back round to it.
    pub fn includes(&self, named: &Resolved) -> Vec<Resolved> {
        self.checker.includes_of(named)
    }

    /// Every declaration of one kind, across all contexts.
    pub fn all(&self, kind: SymbolKind) -> Vec<Resolved> {
        self.checker.all_of(kind)
    }
}

impl<'a> super::Checker<'a> {
    /// Whether an aggregate's commands and factories can never fail: it
    /// declares no errors, which every `?` and `or` in them has to fail
    /// with, and no invariants. Issuing a command on one held, or calling
    /// one of its factories, then gives back the aggregate itself, with no
    /// `Result` around it, as a Rust function that can't fail does.
    pub(crate) fn never_fails(&self, aggregate: &Resolved) -> bool {
        let Some(context) = self.program.contexts.get(&aggregate.context) else {
            return false;
        };

        let decl = context
            .aggregates
            .iter()
            .find(|a| a.name.name == aggregate.name);

        decl.is_some_and(|a| a.errors.is_empty() && a.invariants.is_empty())
    }

    /// Every declaration of one kind, across all contexts.
    pub(super) fn all_of(&self, kind: SymbolKind) -> Vec<Resolved> {
        let mut found: Vec<Resolved> = (self.tables.iter())
            .flat_map(|(context, table)| {
                table
                    .symbols
                    .iter()
                    .filter(|(_, s)| s.kind == kind)
                    .map(move |(name, _)| Resolved {
                        context: context.clone(),
                        name: name.clone(),
                        kind,
                    })
            })
            .collect();

        found.sort_by(|a, b| (&a.context, &a.name).cmp(&(&b.context, &b.name)));

        found
    }
}
