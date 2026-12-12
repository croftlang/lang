//! The types a body's expressions can have.

use std::fmt;

use crate::symbols::SymbolKind;

/// Shifts stay below the width of the smallest `Int` on any target, 32 bits.
pub const MAX_SHIFT: i64 = 32;

/// The most decimal places a `Decimal` can have, so its value fits 32 bits.
pub const MAX_PLACES: i64 = 6;

/// A declaration a name refers to: its context, its full name there, and its kind.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Resolved {
    pub context: String,
    pub name: String,
    pub kind: SymbolKind,
}

/// The type of an expression, as checking and code generation see it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Type {
    Int,
    Float,
    /// A fixed-point number with this many decimal places, kept as a whole
    /// number of hundredths for `Decimal<2>`.
    Decimal(u32),
    Bool,
    String,
    /// A string that holds at most this many characters. Only code
    /// generation makes one, once it has worked out how long a string can
    /// be; the checker never does, so every rule about `String` sees it as one.
    Text(u16),
    /// At most this many characters borrowed from a string that stays put
    /// until the function returns, such as each part of a `split`. Only code
    /// generation makes one.
    Borrowed(u16),
    /// A sequence of bytes, each from 0 to 255: file contents, a save, a
    /// network message.
    Bytes,
    /// Bytes that hold at most this many values. Only code generation makes
    /// one, as it does `Text` for a string; the checker sees it as `Bytes`.
    SizedBytes(u16),
    Unit,
    List(Box<Type>),
    /// A list that holds at most this many items. Only code generation makes
    /// one, as it does `Text` for a string; the checker sees it as a `List`.
    SizedList(Box<Type>, u16),
    /// Keys, each with a value, such as how many of each item the player holds.
    Map(Box<Type>, Box<Type>),
    /// Items of one type, each held once, such as the rooms a player has seen.
    Set(Box<Type>),
    Option(Box<Type>),
    Result(Box<Type>, Box<Type>),
    /// A value, entity, aggregate, enum, identity, error, error set or event.
    Named(Resolved),
    /// One of several errors, such as what loading, changing and saving can fail with.
    Errors(Vec<Type>),
    /// A port a service calls, by the name `calls` gives it, such as `Keyboard`.
    Port(Resolved),
    /// A repository a service calls, by the name `calls` gives it, such as `Rooms`.
    Repository(Resolved),
    /// A channel a service calls, such as `Orders`.
    Channel(Resolved),
    /// A function of a named signature, such as `Handler`: called with
    /// `handler(request)`.
    Signature(Resolved),
    /// The rest of a chain: the last parameter of a named signature or a
    /// function, called with that one's other parameters, as in
    /// `next(ctx)`, and giving back what that one does. `Next<Middleware>`
    /// is the rest of a chain of the named signature `Middleware`, for a
    /// function that takes other parameters than the chain's own.
    Next(Option<Resolved>),
    /// Not known: after an error has been reported, or the item type of `None`.
    Unknown,
}

impl Type {
    /// A `List` of `item`.
    pub fn list(item: Type) -> Type {
        Type::List(Box::new(item))
    }

    /// A `Map` from `key` to `value`.
    pub fn map(key: Type, value: Type) -> Type {
        Type::Map(Box::new(key), Box::new(value))
    }

    /// A `Set` of `item`.
    pub fn set(item: Type) -> Type {
        Type::Set(Box::new(item))
    }

    /// An `Option` of `item`.
    pub fn option(item: Type) -> Type {
        Type::Option(Box::new(item))
    }

    /// A `Result` that is `value` on success and `error` on failure.
    pub fn result(value: Type, error: Type) -> Type {
        Type::Result(Box::new(value), Box::new(error))
    }

    /// What the domain body gives back: `Unit`, or any error at all, which
    /// stops the program. The error type has no name, so messages never show it.
    pub fn domain_result() -> Type {
        Type::result(Type::Unit, Type::Errors(Vec::new()))
    }

    /// Whether the type is any error at all, which only the domain body can fail with.
    pub fn is_any_error(&self) -> bool {
        matches!(self, Type::Errors(errors) if errors.is_empty())
    }

    /// Whether the type is what the domain body gives back.
    pub fn is_domain_result(&self) -> bool {
        matches!(self, Type::Result(value, error) if **value == Type::Unit && error.is_any_error())
    }

    /// Whether the type is not known.
    pub fn is_unknown(&self) -> bool {
        matches!(self, Type::Unknown)
    }

    /// Whether the type is a number, or not known.
    pub fn is_number(&self) -> bool {
        matches!(
            self,
            Type::Int | Type::Float | Type::Decimal(_) | Type::Unknown
        )
    }

    /// The declaration behind a named type, if it is one of `kinds`.
    pub fn named(&self, kinds: &[SymbolKind]) -> Option<&Resolved> {
        match self {
            Type::Named(named) if kinds.contains(&named.kind) => Some(named),
            _ => None,
        }
    }
}

impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Type::Int => write!(f, "Int"),
            Type::Float => write!(f, "Float"),
            Type::Decimal(places) => write!(f, "Decimal<{places}>"),
            Type::Bool => write!(f, "Bool"),
            Type::String | Type::Text(_) | Type::Borrowed(_) => write!(f, "String"),
            Type::Bytes | Type::SizedBytes(_) => write!(f, "Bytes"),
            Type::Unit => write!(f, "Unit"),
            Type::List(item) | Type::SizedList(item, _) => write!(f, "List<{item}>"),
            Type::Map(key, value) => write!(f, "Map<{key}, {value}>"),
            Type::Set(item) => write!(f, "Set<{item}>"),
            Type::Option(item) => write!(f, "Option<{item}>"),
            Type::Result(value, error) => write!(f, "Result<{value}, {error}>"),
            Type::Named(named)
            | Type::Port(named)
            | Type::Repository(named)
            | Type::Channel(named)
            | Type::Signature(named) => {
                write!(f, "{}", named.name)
            }
            Type::Next(None) => {
                write!(f, "Next")
            }
            Type::Next(Some(chain)) => {
                write!(f, "Next<{}>", chain.name)
            }
            Type::Errors(errors) => {
                let names: Vec<String> = errors.iter().map(Type::to_string).collect();
                write!(f, "{}", names.join(" or "))
            }
            Type::Unknown => write!(f, "_"),
        }
    }
}
