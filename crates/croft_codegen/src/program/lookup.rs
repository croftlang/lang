//! Looking up what generated code needs to know about declarations: their
//! parameters and results.

use croft_analysis::symbols::{split_name, SymbolKind};
use croft_analysis::types::Resolved;
use croft_analysis::Type;
use croft_syntax::ast::{ConstraintUse, ExprKind};

use crate::function::has_contents_constraint;
use crate::types::bounds::{is_bytes, is_string, list_item};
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
    /// Parameters of a function, service operation or constraint declared
    /// in Croft.
    pub fn parameters_of(&self, found: &Resolved) -> Vec<(String, Type)> {
        let context = &self.program.contexts[&found.context];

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

    /// What a function gives back.
    pub fn function_result(
        &self,
        context: &str,
        function: &croft_syntax::ast::FunctionDecl,
    ) -> Type {
        // A service's operation or named signature looks its types up from
        // inside the service.
        let service = split_name(&function.name.name).map(|(service, _)| service);

        match &function.return_type {
            Some(ty) => self.model.lower_type(context, service, ty),
            None => Type::Unit,
        }
    }

    /// What a function or private operation gives back, when
    /// its strings have bounds: a `Length` on its result, or what its body
    /// was found to give.
    pub fn result_of(&self, found: &Resolved) -> Option<Type> {
        let operation = found.kind == SymbolKind::Operation;

        if !matches!(found.kind, SymbolKind::Function) && !operation {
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
        if self.facts.function_values.contains(found) {
            return Some(self.declared_result(&found.context, decl));
        }

        // A `Length` on a list says how many items it holds, but the
        // strings in it are as long as the body makes them (decision Q).
        if self.has_result_bound(&found.context, decl) {
            let declared = self.declared_result(&found.context, decl);

            return match self.results.borrow().get(found) {
                Some(body) if self.sizes_inside_from_body(found) => {
                    Some(self.within_declared(&declared, body))
                }
                _ => Some(declared),
            };
        }

        self.results.borrow().get(found).cloned()
    }

    /// What `found` gives back as declared, or `Unit` when it isn't a
    /// function.
    pub(crate) fn declared_result_of(&self, found: &Resolved) -> Type {
        match self.function_decl(found) {
            Some(decl) => self.declared_result(&found.context, decl),
            None => Type::Unit,
        }
    }

    /// Whether `found`, a function whose result has a `Length`, holds
    /// strings or `Bytes` with none of their own inside it, such as the
    /// items of `List<String> & Length(0, 4)`. Those are sized from what
    /// its body gives back, as a result with no `Length` is.
    pub(crate) fn sizes_inside_from_body(&self, found: &Resolved) -> bool {
        found.kind == SymbolKind::Function
            && !self.facts.function_values.contains(found)
            && self.function_decl(found).is_some()
            && holds_shared_text_inside(&self.declared_result_of(found))
    }

    /// `declared`, a result's declared type, with room in each string or
    /// `Bytes` inside it that has no `Length` of its own for as much as
    /// `body`, what its body gives back, makes it. It never has less room
    /// than a string with no `Length` holds, and everything else keeps the
    /// room `declared` gives it.
    pub(crate) fn within_declared(&self, declared: &Type, body: &Type) -> Type {
        if let (Some(item), Some(given)) = (list_item(declared), list_item(body)) {
            let item = self.inside_declared(item, given);
            return self.list_with_room(item, self.capacity(declared));
        }

        match (declared, body) {
            (Type::Option(item), Type::Option(given)) => {
                Type::option(self.inside_declared(item, given))
            }
            (Type::Set(item), Type::Set(given)) => Type::set(self.inside_declared(item, given)),
            (Type::Map(key, value), Type::Map(given_key, given_value)) => Type::map(
                self.inside_declared(key, given_key),
                self.inside_declared(value, given_value),
            ),
            (Type::Result(value, error), Type::Result(given, _)) => {
                Type::result(self.inside_declared(value, given), (**error).clone())
            }
            _ => declared.clone(),
        }
    }

    /// What `within_declared` keeps of a part inside a result: a string or
    /// `Bytes` with no `Length` of its own with room for what `body` holds.
    fn inside_declared(&self, declared: &Type, body: &Type) -> Type {
        match declared {
            Type::String if is_string(body) => self.wider(declared, body),
            Type::Bytes if is_bytes(body) => self.wider(declared, body),
            _ => self.within_declared(declared, body),
        }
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
    /// An operation whose
    /// result's `Length` names a parameter, such as `Files.read(path, most)`,
    /// for the most any call asks for, and never less than a `Bytes` with no
    /// `Length` holds.
    pub fn operation_result(&self, port: &Resolved, operation: &str) -> Type {
        let operations = self.model.operations_of(port);

        let Some(op) = operations.into_iter().find(|op| op.name == operation) else {
            return Type::Unknown;
        };

        let named = (op.parameters.iter()).any(|(name, _, _)| {
            Self::length_names(op.result_constraints).is_some_and(|named| named == name)
        });

        if named {
            let key = (port.clone(), operation.to_string());
            let asked = self.facts.result_lengths.get(&key).copied().unwrap_or(0);
            let most = asked.max(self.sizes.bytes_capacity);

            return with_bytes(&op.result, &self.bytes_type(most));
        }

        self.port_result_type(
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
}

/// Whether `ty` holds a string or `Bytes` of the shared size, one with no
/// `Length` of its own, inside a list, set, map, option or result.
pub(crate) fn holds_shared_text_inside(ty: &Type) -> bool {
    let shared =
        |ty: &Type| matches!(ty, Type::String | Type::Bytes) || holds_shared_text_inside(ty);

    match ty {
        Type::List(item) | Type::SizedList(item, _) | Type::Set(item) | Type::Option(item) => {
            shared(item)
        }
        Type::Map(key, value) => shared(key) || shared(value),
        Type::Result(value, _) => shared(value),
        _ => false,
    }
}
