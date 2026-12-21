//! Building a context's symbol table from its declarations.

use croft_syntax::ast::{FunctionKind, Identifier};
use croft_syntax::Diagnostic;

use super::{SymbolKind, SymbolTable};
use crate::program::Context;

/// Lists every name a context declares, reporting names declared twice.
pub fn build_table(context: &Context, errors: &mut Vec<Diagnostic>) -> SymbolTable {
    let mut table = SymbolTable::default();
    let mut add = |names: Vec<&Identifier>, kind| table.add_all(names, "", kind, errors);

    add(
        context.values.iter().map(|v| &v.name).collect(),
        SymbolKind::Value,
    );

    add(
        context.enums.iter().map(|e| &e.name).collect(),
        SymbolKind::Enum,
    );

    add(
        context.errors.iter().map(|e| &e.name).collect(),
        SymbolKind::Error,
    );

    add(
        context.consts.iter().map(|c| &c.name).collect(),
        SymbolKind::Const,
    );

    add(
        context.constraints.iter().map(|c| &c.name).collect(),
        SymbolKind::Constraint,
    );

    add(
        context.ports.iter().map(|p| &p.name).collect(),
        SymbolKind::Port,
    );

    add(
        context.adapters.iter().map(|a| &a.name).collect(),
        SymbolKind::Adapter,
    );

    add(
        context.channels.iter().map(|c| &c.name).collect(),
        SymbolKind::Channel,
    );

    add(
        context.signatures.iter().map(|s| &s.name).collect(),
        SymbolKind::Signature,
    );

    // A service split across files is one service, named once.
    let mut services: Vec<&Identifier> = Vec::new();

    for part in &context.services {
        if !services.iter().any(|name| name.name == part.name.name) {
            services.push(&part.name);
        }
    }

    add(services, SymbolKind::Service);

    for function in &context.functions {
        let kind = match function.kind {
            FunctionKind::Service => SymbolKind::Operation,
            _ => SymbolKind::Function,
        };

        add(vec![&function.name], kind);
    }

    table
}
