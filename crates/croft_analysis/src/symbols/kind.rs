//! The kinds of thing a name can refer to.

/// What kind of declaration a name refers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SymbolKind {
    Value,
    Entity,
    Aggregate,
    Enum,
    Identity,
    Error,
    ErrorSet,
    Event,
    Command,
    Factory,
    Constraint,
    Const,
    Function,
    /// A service, which holds operations.
    Service,
    /// One of a service's operations, `Movement.take`, or the domain's body.
    Operation,
    Translation,
    Policy,
    Port,
    Adapter,
    Repository,
    /// A queue of values that tasks pass to each other.
    Channel,
    /// A function type: `signature Handler(request: Request): Response`.
    Signature,
}

impl SymbolKind {
    /// Whether a name of this kind can be used as a type.
    pub fn is_type(self) -> bool {
        use SymbolKind::*;

        matches!(
            self,
            Value | Entity | Aggregate | Enum | Identity | Error | ErrorSet | Event | Signature
        )
    }

    /// The kind with its article, for messages, such as `a value`.
    pub fn describe(self) -> &'static str {
        use SymbolKind::*;

        match self {
            Value => "a value",
            Entity => "an entity",
            Aggregate => "an aggregate",
            Enum => "an enum",
            Identity => "an identity",
            Error => "an error",
            ErrorSet => "an aggregate's errors",
            Event => "an event",
            Command => "a command",
            Factory => "a factory",
            Constraint => "a constraint",
            Const => "a constant",
            Function => "a function",
            Service => "a service",
            Operation => "an operation",
            Translation => "a translation",
            Policy => "a policy",
            Port => "a port",
            Adapter => "an adapter",
            Repository => "a repository",
            Channel => "a channel",
            Signature => "a named signature",
        }
    }
}
