//! Declarations with behaviour, and the boundary with the outside world.

use super::{CalledPort, ConstraintUse, Decorator, Expr, Identifier, Parameter, Path, TypeExpr};

/// Which kind of declaration a `FunctionDecl` is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FunctionKind {
    Function,
    /// The operation of a port or adapter: a function with `@port` or
    /// `@adapter(...)` above it.
    Operation,
    /// A function type with a name and no body: `@signature fn
    /// Handler(request: Request): Response`.
    Signature,
}

/// Anything with a signature: functions, service operations, named
/// signatures and port or adapter operations.
#[derive(Debug, Clone, PartialEq)]
pub struct FunctionDecl {
    pub doc: Vec<String>,
    pub kind: FunctionKind,
    pub name: Identifier,
    /// `T` in `fn first<T>(items: List<T>): Option<T>`.
    pub type_parameters: Vec<Identifier>,
    pub parameters: Option<Vec<Parameter>>,
    pub return_type: Option<TypeExpr>,
    pub return_constraints: Vec<ConstraintUse>,
    /// The ports the body calls. Nothing writes these: analysis fills them
    /// in from the port functions the body calls by name.
    pub calls: Vec<CalledPort>,
    pub body: Option<Expr>,
    /// The decorators written above it: `@io`, `@port`, `@task` and the like.
    pub decorators: Vec<Decorator>,
}

impl FunctionDecl {
    /// The decorator `@name` written above it, if there is one.
    pub fn decorator(&self, name: &str) -> Option<&Decorator> {
        self.decorators.iter().find(|d| d.name.name == name)
    }

    /// Whether `@name` is written above it.
    pub fn has(&self, name: &str) -> bool {
        self.decorator(name).is_some()
    }

    /// The port function an `@adapter(console.print)` fills, if it's one.
    pub fn adapted_port(&self) -> Option<Path> {
        let decorator = self.decorator("adapter")?;

        decorator.arguments.first().and_then(Expr::as_path)
    }

    /// Whether it may reach the outside world: it's marked `@io`, or it's
    /// an `@adapter` or a `@task`, which count as `@io` without saying.
    pub fn is_marked_io(&self) -> bool {
        self.has("io") || self.has("adapter") || self.has("task") || self.has("port")
    }
}

/// What the program needs from outside, by signature only. Each `@port fn`
/// is one, holding itself as its one operation.
#[derive(Debug, Clone, PartialEq)]
pub struct PortDecl {
    pub doc: Vec<String>,
    pub name: Identifier,
    pub operations: Vec<FunctionDecl>,
}

/// `channel orders: Channel<Order> & Length(0, 8)`: a queue of messages
/// tasks pass to each other, holding at most as many as its `Length` says.
#[derive(Debug, Clone, PartialEq)]
pub struct ChannelDecl {
    pub doc: Vec<String>,
    pub name: Identifier,
    /// The type of each message, written in `Channel<...>`, with its own
    /// constraints, such as `String & Length(0, 32)`.
    pub item: TypeExpr,
    /// The constraints after `Channel<...>`: the `Length` that counts its
    /// messages.
    pub constraints: Vec<ConstraintUse>,
}

/// What fills a port on a target. Each `@adapter(console.print) fn` is one,
/// holding itself, named as the port's function, as its one operation.
#[derive(Debug, Clone, PartialEq)]
pub struct AdapterDecl {
    pub doc: Vec<String>,
    pub name: Identifier,
    pub port: Path,
    pub operations: Vec<FunctionDecl>,
}
