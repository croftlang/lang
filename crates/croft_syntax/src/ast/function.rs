//! Declarations with behaviour, and the boundary with the outside world.

use super::{CalledPort, ConstraintUse, Expr, Field, Identifier, Parameter, Path, TypeExpr};

/// Which kind of declaration a `FunctionDecl` is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FunctionKind {
    Function,
    /// An operation of a service, written with `fn` inside `service Name { ... }`.
    Service,
    /// An operation of a port or adapter, written with `fn`.
    Operation,
    /// A function type with a name and no body: `signature Handler(request:
    /// Request): Response`.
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
    /// The contract lines, such as `from != to`: constraints without a name.
    pub preconditions: Vec<Expr>,
    /// The ports a service operation calls: `calls { Screen, Keyboard }`.
    pub calls: Vec<CalledPort>,
    pub body: Option<Expr>,
}

/// `service Movement { fn take(...) = ... }`, or the part of one written in a
/// single file under a `service Movement` header line.
#[derive(Debug, Clone, PartialEq)]
pub struct ServiceDecl {
    pub doc: Vec<String>,
    pub name: Identifier,
    /// The operations this part lets other services call: `export { play,
    /// start }`, anywhere among the operations. Lists written more than once,
    /// here or in other parts of the service, join.
    pub exports: Vec<Identifier>,
    /// The ports this part's operations call when they don't list their own:
    /// `calls { Rooms, Screen }`, anywhere among the operations. Lists
    /// written more than once join.
    pub calls: Vec<CalledPort>,
    pub operations: Vec<FunctionDecl>,
    /// The named signatures written in this part, `signature Handler(ctx:
    /// Context): Body`, which hold operations and are named after the
    /// service, `Kernel.Handler`.
    pub signatures: Vec<FunctionDecl>,
}

/// `port Screen { fn clear() }`: what the program needs from outside, by
/// signature only.
#[derive(Debug, Clone, PartialEq)]
pub struct PortDecl {
    pub doc: Vec<String>,
    pub name: Identifier,
    pub operations: Vec<FunctionDecl>,
}

/// `channel Orders: Order where Length(0, 8)`: a queue of values tasks
/// pass to each other, holding at most as many as its `Length` says.
#[derive(Debug, Clone, PartialEq)]
pub struct ChannelDecl {
    pub doc: Vec<String>,
    pub name: Identifier,
    /// The type of each value it holds.
    pub item: TypeExpr,
    pub constraints: Vec<ConstraintUse>,
}

/// `adapter SpectrumScreen for Screen { ... }`, or the part of one written in
/// a single file under an `adapter SpectrumScreen for Screen` header line.
#[derive(Debug, Clone, PartialEq)]
pub struct AdapterDecl {
    pub doc: Vec<String>,
    pub name: Identifier,
    pub port: Path,
    pub fields: Vec<Field>,
    pub operations: Vec<FunctionDecl>,
}
