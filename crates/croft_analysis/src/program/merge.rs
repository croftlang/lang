//! Joining the parts of a module written in different files, and reading
//! its decorated functions: each `@port fn` is a port with one operation,
//! and each `@adapter(...) fn` an adapter for that port.

use croft_syntax::ast::*;

use super::{AdapterPart, Context};

impl Context {
    /// An empty context named `name`.
    pub(super) fn new(name: Identifier) -> Context {
        Context {
            doc: Vec::new(),
            name,
            exports: Vec::new(),
            imports: Vec::new(),
            values: Vec::new(),
            enums: Vec::new(),
            errors: Vec::new(),
            consts: Vec::new(),
            constraints: Vec::new(),
            signatures: Vec::new(),
            functions: Vec::new(),
            ports: Vec::new(),
            adapters: Vec::new(),
            channels: Vec::new(),
            is_standard: false,
            parts: Vec::new(),
            adapter_parts: Vec::new(),
        }
    }

    /// Adds one part's declarations.
    pub(super) fn add_items(&mut self, items: Vec<ContextItem>) {
        for item in items {
            match item {
                ContextItem::Export(paths) => self.exports.extend(paths),
                ContextItem::Import(import) => self.imports.push(import),
                ContextItem::Value(value) => self.values.push(value),
                ContextItem::Enum(enum_decl) => self.enums.push(enum_decl),
                ContextItem::Error(error) => self.errors.push(error),
                ContextItem::Const(constant) => self.consts.push(constant),
                ContextItem::Constraint(constraint) => self.constraints.push(constraint),
                ContextItem::Signature(signature) => self.signatures.push(signature),
                ContextItem::Function(function) => self.add_function(function),
                ContextItem::Channel(channel) => self.channels.push(channel),
            }
        }
    }

    /// Adds a function: a port with itself as its operation for `@port`, an
    /// adapter for `@adapter(...)`, and otherwise a function.
    fn add_function(&mut self, function: FunctionDecl) {
        if function.has("port") {
            let mut operation = function.clone();
            operation.kind = FunctionKind::Operation;

            self.ports.push(PortDecl {
                doc: function.doc,
                name: function.name,
                operations: vec![operation],
            });

            return;
        }

        let Some(port) = function.adapted_port() else {
            self.functions.push(function);
            return;
        };

        // The adapter is named as its function, and its operation as the
        // port's, which is what an adapter's operation was matched by.
        let mut operation = function.clone();
        operation.kind = FunctionKind::Operation;
        operation.name = Identifier {
            name: port.last().name.clone(),
            span: function.name.span,
        };

        self.adapter_parts.push(AdapterPart {
            name: function.name.clone(),
            port: port.clone(),
        });

        self.adapters.push(AdapterDecl {
            doc: function.doc,
            name: function.name,
            port,
            fields: Vec::new(),
            operations: vec![operation],
        });
    }
}
