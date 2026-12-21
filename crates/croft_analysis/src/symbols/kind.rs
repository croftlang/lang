//! The kinds of thing a name can refer to.

/// What kind of declaration a name refers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SymbolKind {
    Value,
    Enum,
    Error,
    Constraint,
    Const,
    Function,
    /// A service, which holds operations.
    Service,
    /// One of a service's operations, `Movement.take`.
    Operation,
    Port,
    Adapter,
    /// A queue of values that tasks pass to each other.
    Channel,
    /// A function type: `signature Handler(request: Request): Response`.
    Signature,
}

impl SymbolKind {
    /// Whether a name of this kind can be used as a type.
    pub fn is_type(self) -> bool {
        use SymbolKind::*;

        matches!(self, Value | Enum | Error | Signature)
    }

    /// The kind with its article, for messages, such as `a struct`.
    pub fn describe(self) -> &'static str {
        use SymbolKind::*;

        match self {
            Value => "a struct",
            Enum => "an enum",
            Error => "an error",
            Constraint => "a constraint",
            Const => "a constant",
            Function => "a function",
            Service => "a service",
            Operation => "an operation",
            Port => "a port",
            Adapter => "an adapter",
            Channel => "a channel",
            Signature => "a named signature",
        }
    }
}
