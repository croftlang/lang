//! Joining the parts of a context, a service and an adapter,
//! written in different files.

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
            services: Vec::new(),
            ports: Vec::new(),
            adapters: Vec::new(),
            channels: Vec::new(),
            is_standard: false,
            parts: Vec::new(),
            adapter_parts: Vec::new(),
        }
    }

    /// Adds one part's declarations, joining each service and adapter to any
    /// of the same name.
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
                ContextItem::Function(function) => self.functions.push(function),
                ContextItem::Service(part) => self.add_service(part),
                ContextItem::Port(port) => self.ports.push(port),
                ContextItem::Adapter(part) => self.add_adapter(part),
                ContextItem::Channel(channel) => self.channels.push(channel),
            }
        }
    }

    /// Adds an adapter, or joins it to one of the same name from another
    /// file. The first part's port is the adapter's; checking reports any
    /// part that names a different one.
    fn add_adapter(&mut self, part: AdapterDecl) {
        self.adapter_parts.push(AdapterPart {
            name: part.name.clone(),
            port: part.port.clone(),
        });

        let existing = (self.adapters.iter_mut()).find(|a| a.name.name == part.name.name);

        let Some(adapter) = existing else {
            self.adapters.push(part);
            return;
        };

        if adapter.doc.is_empty() {
            adapter.doc = part.doc;
        }

        adapter.fields.extend(part.fields);
        adapter.operations.extend(part.operations);
    }

    /// Adds one file's part of a service. Each operation joins the context's
    /// functions under its full name, `Movement.take`, and each named
    /// signature its signatures, `Movement.Step`. Both call the ports the
    /// part lists unless they list their own.
    fn add_service(&mut self, part: ServiceDecl) {
        for operation in &part.operations {
            let mut function = operation.clone();

            function.name = Identifier {
                name: format!("{}.{}", part.name.name, operation.name.name),
                span: operation.name.span,
            };

            if function.calls.is_empty() {
                function.calls = part.calls.clone();
            }

            self.functions.push(function);
        }

        for signature in &part.signatures {
            let mut named = signature.clone();

            named.name = Identifier {
                name: format!("{}.{}", part.name.name, signature.name.name),
                span: signature.name.span,
            };

            if named.calls.is_empty() {
                named.calls = part.calls.clone();
            }

            self.signatures.push(named);
        }

        self.services.push(part);
    }
}
