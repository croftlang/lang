//! Looking up what generated code needs to know about declarations: their
//! parameters, results, identities and event keys.

use croft_analysis::symbols::{split_name, SymbolKind};
use croft_analysis::types::Resolved;
use croft_analysis::Type;
use croft_syntax::ast::{ConstraintUse, ExprKind};

use crate::function::has_contents_constraint;
use crate::names::c_field;
use crate::Generator;

/// `ty` with `bytes` for its `Bytes`, alone or as what an `Option` or a
/// successful `Result` holds.
fn with_bytes(ty: &Type, bytes: &Type) -> Type {
    match ty {
        Type::Bytes => bytes.clone(),
        Type::Option(item) => Type::option(with_bytes(item, bytes)),
        Type::Result(value, error) => Type::result(with_bytes(value, bytes), (**error).clone()),
        other => other.clone(),
    }
}

impl<'a> Generator<'a> {
    /// Parameters of a function, translation, service, constraint or factory
    /// declared in Croft.
    pub fn parameters_of(&self, found: &Resolved) -> Vec<(String, Type)> {
        let context = &self.program.contexts[&found.context];

        if found.kind == SymbolKind::Factory {
            let Some((aggregate, factory)) = split_name(&found.name) else {
                return Vec::new();
            };

            let aggregate = Resolved {
                context: found.context.clone(),
                name: aggregate.to_string(),
                kind: SymbolKind::Aggregate,
            };

            return self.factory_parameters(&aggregate, factory);
        }

        let parameters = if found.kind == SymbolKind::Constraint {
            context
                .constraints
                .iter()
                .find(|c| c.name.name == found.name)
                .map(|c| c.parameters.as_slice())
        } else {
            context
                .functions
                .iter()
                .find(|f| f.name.name == found.name)
                .and_then(|f| f.parameters.as_deref())
        };

        // An operation's parameters are looked up from inside its service.
        let service = match found.kind {
            SymbolKind::Operation => split_name(&found.name).map(|(service, _)| service),
            _ => None,
        };

        let lowered = self.lower_parameters(&found.context, service, parameters.unwrap_or(&[]));

        if found.kind == SymbolKind::Constraint {
            return lowered;
        }

        (lowered.into_iter().enumerate())
            .map(|(index, (name, ty))| (name, self.inferred_parameter(found, index, ty)))
            .collect()
    }

    /// Parameters of a port operation, each bounded by its `Length`.
    pub fn operation_parameters(&self, port: &Resolved, operation: &str) -> Vec<(String, Type)> {
        let operations = self.model.operations_of(port);
        let operation = operations.into_iter().find(|op| op.name == operation);

        (operation.into_iter())
            .flat_map(|op| op.parameters.into_iter().zip(op.parameter_types))
            .map(|((name, ty, constraints), written)| {
                let ty = self.written_parameter_type(&port.context, ty, constraints, written);
                (name, ty)
            })
            .collect()
    }

    /// Parameters of an aggregate's command.
    pub fn command_parameters(&self, aggregate: &Resolved, command: &str) -> Vec<(String, Type)> {
        let context = &self.program.contexts[&aggregate.context];

        let decl = context
            .aggregates
            .iter()
            .find(|a| a.name.name == aggregate.name);

        let command = decl.and_then(|a| a.commands.iter().find(|c| c.name.name == command));
        let parameters = command.and_then(|c| c.parameters.as_deref()).unwrap_or(&[]);

        self.lower_parameters(&aggregate.context, Some(&aggregate.name), parameters)
    }

    /// Whether an aggregate's commands and factories can never fail: it
    /// declares no errors, and every `?` and `or` in them has to fail with
    /// one of those, and no invariants. They then give back the aggregate
    /// itself, with no `Result` around it, and a command changes it where
    /// it is.
    pub fn never_fails(&self, aggregate: &Resolved) -> bool {
        let context = &self.program.contexts[&aggregate.context];

        let decl = context
            .aggregates
            .iter()
            .find(|a| a.name.name == aggregate.name);

        decl.is_some_and(|a| a.errors.is_empty() && a.invariants.is_empty())
    }

    /// Whether an aggregate declares any events, so its commands and
    /// factories mark where their events start, to undo them on failure.
    pub fn raises_events(&self, aggregate: &Resolved) -> bool {
        let context = &self.program.contexts[&aggregate.context];

        let decl = context
            .aggregates
            .iter()
            .find(|a| a.name.name == aggregate.name);

        decl.is_some_and(|a| !a.events.is_empty())
    }

    /// The aggregate a factory makes, given the factory.
    pub fn factory_aggregate(&self, factory: &Resolved) -> Option<Resolved> {
        let (aggregate, _) = split_name(&factory.name)?;

        Some(Resolved {
            context: factory.context.clone(),
            name: aggregate.to_string(),
            kind: SymbolKind::Aggregate,
        })
    }

    /// Parameters of an aggregate's factory.
    pub fn factory_parameters(&self, aggregate: &Resolved, factory: &str) -> Vec<(String, Type)> {
        let context = &self.program.contexts[&aggregate.context];

        let decl = context
            .aggregates
            .iter()
            .find(|a| a.name.name == aggregate.name);

        let factory = decl.and_then(|a| a.factories.iter().find(|f| f.name.name == factory));
        let parameters = factory.and_then(|f| f.parameters.as_deref()).unwrap_or(&[]);

        self.lower_parameters(&aggregate.context, Some(&aggregate.name), parameters)
    }

    /// What a function gives back. A domain's body can fail with any error.
    pub fn function_result(
        &self,
        context: &str,
        function: &croft_syntax::ast::FunctionDecl,
    ) -> Type {
        // A service's operation or named signature looks its types up from
        // inside the service. Any other name with a dot is an aggregate's,
        // which the lookup leaves alone when it names no service.
        let service = split_name(&function.name.name).map(|(service, _)| service);

        match &function.return_type {
            Some(ty) => self.model.lower_type(context, service, ty),
            None if function.kind == croft_syntax::ast::FunctionKind::Domain => {
                Type::result(Type::Unit, Type::Errors(Vec::new()))
            }
            None => Type::Unit,
        }
    }

    /// What a function, translation or private operation gives back, when
    /// its strings have bounds: a `Length` on its result, or what its body
    /// was found to give.
    pub fn result_of(&self, found: &Resolved) -> Option<Type> {
        let operation = found.kind == SymbolKind::Operation;

        if !matches!(found.kind, SymbolKind::Function | SymbolKind::Translation) && !operation {
            return None;
        }

        let decl = (self.program.contexts.get(&found.context))
            .and_then(|context| context.functions.iter().find(|f| f.name.name == found.name))?;

        // An exported operation's size is what it declares: a `Length` on
        // its result, or else its type's shared size. Only a private one is
        // sized from its body, since every caller is visible.
        if operation && !self.is_private(found) {
            return (self.has_result_bound(&found.context, decl))
                .then(|| self.declared_result(&found.context, decl));
        }

        // A function held as a value of a signature gives back what the
        // signature does, so every call through it agrees.
        if self.has_result_bound(&found.context, decl) || self.facts.function_values.contains(found)
        {
            return Some(self.declared_result(&found.context, decl));
        }

        self.results.borrow().get(found).cloned()
    }

    /// Whether a function's result is bounded where it's declared: by a
    /// `Length`, or by constraints on its type arguments.
    fn has_result_bound(&self, context: &str, decl: &croft_syntax::ast::FunctionDecl) -> bool {
        (decl.return_type.as_ref()).is_some_and(has_contents_constraint)
            || self
                .length_bound(context, &decl.return_constraints)
                .is_some()
    }

    /// What a function or signature gives back as declared: bounded by a
    /// `Length` on its result, or by its type arguments' constraints, and
    /// otherwise its type as written.
    pub fn declared_result(&self, context: &str, decl: &croft_syntax::ast::FunctionDecl) -> Type {
        let declared = self.function_result(context, decl);

        // A result whose type arguments have constraints keeps what it holds
        // in their sizes.
        if let Some(written) = (decl.return_type.as_ref()).filter(|w| has_contents_constraint(w)) {
            let constraints = &decl.return_constraints;
            return self.written_parameter_type(context, declared, constraints, Some(written));
        }

        if self
            .length_bound(context, &decl.return_constraints)
            .is_some()
        {
            return self.parameter_type(context, declared, &decl.return_constraints);
        }

        declared
    }

    /// Whether a function's result has a `Length` of its own, so its body
    /// is held to that rather than giving its size.
    pub fn has_result_length(&self, found: &Resolved) -> bool {
        (self.program.contexts.get(&found.context))
            .and_then(|context| context.functions.iter().find(|f| f.name.name == found.name))
            .is_some_and(|decl| {
                self.length_bound(&found.context, &decl.return_constraints)
                    .is_some()
            })
    }

    /// What a port operation gives back: bounded by a `Length` on its result.
    /// `Storage.load` has room for the largest save, and an operation whose
    /// result's `Length` names a parameter, such as `Files.read(path, most)`,
    /// for the most any call asks for, and never less than a `Bytes` with no
    /// `Length` holds.
    pub fn operation_result(&self, port: &Resolved, operation: &str) -> Type {
        let operations = self.model.operations_of(port);

        let Some(op) = operations.into_iter().find(|op| op.name == operation) else {
            return Type::Unknown;
        };

        if port.context == "Std.Storage" && port.name == "Storage" && operation == "load" {
            return with_bytes(&op.result, &self.stored_bytes());
        }

        let named = (op.parameters.iter()).any(|(name, _, _)| {
            Self::length_names(op.result_constraints).is_some_and(|named| named == name)
        });

        if named {
            let key = (port.clone(), operation.to_string());
            let asked = self.facts.result_lengths.get(&key).copied().unwrap_or(0);
            let mut most = asked.max(self.sizes.bytes_capacity);

            // `FileStorage` reads each save through `Files.read`.
            if port.context == "Std.Files" && self.uses_storage("FileStorage") {
                most = most.max(self.bound(&self.stored_bytes()));
            }

            return with_bytes(&op.result, &self.bytes_type(most));
        }

        self.written_parameter_type(
            &port.context,
            op.result,
            op.result_constraints,
            op.result_type,
        )
    }

    /// The name a `Length` among `constraints` gives as its most, such as
    /// `most` in `Length(0, most)`.
    pub(crate) fn length_names(constraints: &[ConstraintUse]) -> Option<&str> {
        let length = (constraints.iter()).find(|c| !c.each && c.name.text() == "Length")?;

        match &length.arguments.last()?.kind {
            ExprKind::Name(name) => Some(name.as_str()),
            _ => None,
        }
    }

    /// What a queued event is filed under, so saving its aggregate finds it:
    /// the identity, when it is a number. Text identities share one key.
    pub fn event_key(&self, aggregate: &Resolved, identity: &str) -> String {
        let is_number = match self.model.identity_of(aggregate) {
            Type::Named(named) => {
                let context = &self.program.contexts[&named.context];

                context
                    .identities
                    .iter()
                    .any(|i| i.name.name == named.name && i.ty.path.text() == "Int")
            }
            other => other == Type::Int,
        };

        if is_number {
            format!("(croft_int) {identity}")
        } else {
            "0".to_string()
        }
    }

    /// The C name of an aggregate's identity field.
    pub fn identity_field(&self, aggregate: &Resolved) -> String {
        let fields = self.model.fields(aggregate);

        fields
            .into_iter()
            .find(|(_, _, f)| f.is_identity)
            .map_or("id".to_string(), |(name, _, _)| c_field(&name))
    }
}
