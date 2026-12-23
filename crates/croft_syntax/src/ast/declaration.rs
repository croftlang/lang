//! Declarations at context level.

use super::{
    ChannelDecl, ConstraintUse, Expr, ExprKind, Field, FunctionDecl, Identifier, Parameter, Path,
    TypeExpr,
};

/// The part of a module written in one file. The compiler still calls a
/// module a context inside, from when Croft had them.
#[derive(Debug, Clone, PartialEq)]
pub struct ContextDecl {
    pub doc: Vec<String>,
    /// The module's name from the file's header line, `module fares`.
    /// Empty when the file has none, until analysis names the root module.
    pub name: Identifier,
    pub items: Vec<ContextItem>,
}

/// A decorator above a declaration: `@export`, or `@name(arguments)`.
#[derive(Debug, Clone, PartialEq)]
pub struct Decorator {
    pub name: Identifier,
    pub arguments: Vec<Expr>,
    /// The named arguments after the others, in the order written. Only
    /// `@adapter` takes any: `native: ["desktop.c"]` names the C files
    /// that hold its natives, and `libraries: ["sdl3"]` the C libraries
    /// they call.
    pub named: Vec<NamedArgument>,
}

/// A named argument of a decorator: `native: ["desktop.c"]`.
#[derive(Debug, Clone, PartialEq)]
pub struct NamedArgument {
    pub name: Identifier,
    pub value: Expr,
}

impl Decorator {
    /// The decorator as written: `@io`, or `@adapter(console.print)`.
    pub fn text(&self) -> String {
        if self.arguments.is_empty() && self.named.is_empty() {
            return format!("@{}", self.name.name);
        }

        let positional = self.arguments.iter().map(Expr::text);
        let named = (self.named.iter())
            .map(|argument| format!("{}: {}", argument.name.name, argument.value.text()));

        let arguments: Vec<String> = positional.chain(named).collect();

        format!("@{}({})", self.name.name, arguments.join(", "))
    }

    /// The strings the named argument `name` gives, each with where it's
    /// written: one for `native: "desktop.c"`, each item's for `native:
    /// ["a.c", "b.c"]`, and none when the decorator doesn't have it. The
    /// parser only lets a string or a list of strings through.
    pub fn texts(&self, name: &str) -> Vec<Identifier> {
        let Some(argument) = self.named.iter().find(|a| a.name.name == name) else {
            return Vec::new();
        };

        let items = match &argument.value.kind {
            ExprKind::List(items) => items.iter().collect(),
            _ => vec![&argument.value],
        };

        (items.into_iter())
            .filter_map(|item| match &item.kind {
                ExprKind::String(text) => Some(Identifier {
                    name: text.clone(),
                    span: item.span,
                }),
                _ => None,
            })
            .collect()
    }
}

/// One declaration inside a module.
#[derive(Debug, Clone, PartialEq)]
pub enum ContextItem {
    /// The names of declarations with `@export` above them, each placed at
    /// its decorator's name.
    Export(Vec<Path>),
    Import(ImportDecl),
    /// A struct: `struct Booking { ... }`, or `struct Pence: Int` with one value.
    Value(ValueDecl),
    Enum(EnumDecl),
    /// An error with fields, or none: `error Overbooked { requested: Int }`
    /// or `error Closed`. An error with variants is an `Enum` marked as one.
    Error(RecordDecl),
    Const(ConstDecl),
    Constraint(ConstraintDecl),
    /// `signature Handler(request: Request): Response`: a function type.
    Signature(FunctionDecl),
    /// A function, with what its decorators say: `@port` for a port
    /// function, `@adapter(...)` for an adapter, `@task`, `@io`.
    Function(FunctionDecl),
    Channel(ChannelDecl),
}

/// `import { Edge, Path } from Routing`: names imported from another context.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportDecl {
    pub names: Vec<ImportedName>,
    /// A context, or a standard context such as `std.text`.
    pub from: Path,
}

/// A name brought in by `import` or `calls`: `Keyboard`, or `Keyboard as keyboard`
/// to call it something else here.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportedName {
    /// The name as the other context declares it.
    pub path: Path,
    /// The name after `as`, which replaces the declared one.
    pub alias: Option<Identifier>,
}

impl ImportedName {
    /// The name it goes by here: the alias, or the declared name.
    pub fn local_name(&self) -> String {
        match &self.alias {
            Some(alias) => alias.name.clone(),
            None => self.path.text(),
        }
    }

    /// As written: `Keyboard`, or `Keyboard as keyboard`.
    pub fn text(&self) -> String {
        match &self.alias {
            Some(alias) => format!("{} as {}", self.path.text(), alias.name),
            None => self.path.text(),
        }
    }
}

/// A port a service may call, from `calls { ... }`,
/// with the context it comes from when that is written after `from`.
#[derive(Debug, Clone, PartialEq)]
pub struct CalledPort {
    pub name: ImportedName,
    /// A context, or a standard context such as `std.http`. Left out for a
    /// port the code can already see.
    pub from: Option<Path>,
}

/// A struct: named fields with optional invariants.
#[derive(Debug, Clone, PartialEq)]
pub struct ValueDecl {
    pub doc: Vec<String>,
    pub name: Identifier,
    /// `A` and `B` in `struct Pair<A, B> { first: A, second: B }`.
    pub type_parameters: Vec<Identifier>,
    pub fields: Vec<Field>,
    pub invariants: Vec<Invariant>,
    /// Written `struct Score: Int & Range(0, 999_999)`: a type of its own
    /// around one value, held in a single field called `value`.
    pub single: bool,
}

/// `invariant ExitClear or ExitBlocked`
#[derive(Debug, Clone, PartialEq)]
pub struct Invariant {
    pub constraint: ConstraintUse,
    pub error: Option<Expr>,
}

/// An enum variant or an error: a name with optional fields.
#[derive(Debug, Clone, PartialEq)]
pub struct RecordDecl {
    pub doc: Vec<String>,
    pub name: Identifier,
    pub fields: Vec<Field>,
}

/// An enum, or an error with variants. `..Shape` among an enum's variants
/// takes in every variant of another enum, and `..Overbooked` among an
/// error's takes in another error.
#[derive(Debug, Clone, PartialEq)]
pub struct EnumDecl {
    pub doc: Vec<String>,
    pub name: Identifier,
    /// Written `error FerryError { Cancelled, ..Overbooked }`: each of its
    /// variants is an error.
    pub error: bool,
    /// What each `..` names, in the order written.
    pub includes: Vec<Path>,
    pub variants: Vec<RecordDecl>,
}

/// `const MAX_ENEMIES: Int & Range(1, 99) = 16`
#[derive(Debug, Clone, PartialEq)]
pub struct ConstDecl {
    pub doc: Vec<String>,
    pub name: Identifier,
    pub ty: TypeExpr,
    pub constraints: Vec<ConstraintUse>,
    pub value: Expr,
    /// Written `let mut name: T = value` at module level: a value the
    /// module's functions may change, which makes each one that reads or
    /// changes it `@io`.
    pub mutable: bool,
}

/// A constraint function, `@constraint fn Alive(enemy: Room.Enemy): Bool {
/// enemy.hit_points > 0 }`: its parameters and its body, which gives back a
/// `Bool`. The parser checks its decorators and result and keeps only these.
#[derive(Debug, Clone, PartialEq)]
pub struct ConstraintDecl {
    pub doc: Vec<String>,
    pub name: Identifier,
    pub parameters: Vec<Parameter>,
    pub body: Expr,
}
