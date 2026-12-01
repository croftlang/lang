//! Generics. `value Pair<A, B>` and `fn first<T>` are templates: they are
//! checked and compiled only as instances, such as `Pair<Int, String>` or
//! `first<RoomId>`, made where they are used. Making an instance can lead to
//! another, so checking runs in rounds until no new instance is asked for.
//! Each instance is a copy of its template with the type arguments written
//! in, so it is checked and compiled like anything written by hand. A generic
//! function's is added to the context that declares it, so its body means
//! what it means there, whoever calls it; its type arguments are written out
//! in full and may name types the caller doesn't export. A generic value's is
//! added to the context that uses it, or to the one that declares it when the
//! domain uses it, since the domain isn't a context instances can be added to.

mod instantiate;
mod renumber;

pub use instantiate::instance_file;

use croft_syntax::ast::TypeExpr;

/// An instance a context needs: the template, where it is declared, and
/// the types written in for its type parameters.
#[derive(Debug, Clone)]
pub struct Request {
    /// The context the instance is made in: the template's own for a
    /// function, and for a value the one that uses it, or the template's own
    /// when the domain uses it.
    pub context: String,
    pub template_context: String,
    pub template: String,
    pub arguments: Vec<TypeExpr>,
}

/// Two requests are the same when they make the same instance in the same
/// place, however the type arguments were written.
impl PartialEq for Request {
    fn eq(&self, other: &Request) -> bool {
        self.context == other.context
            && self.template_context == other.template_context
            && self.name() == other.name()
    }
}

impl Request {
    /// The instance's name, such as `Pair<Int, String>`.
    pub fn name(&self) -> String {
        instance_name(&self.template, &self.arguments)
    }
}

/// The name of an instance: the template's name with its type arguments,
/// such as `Pair<Int, String>`.
pub fn instance_name(template: &str, arguments: &[TypeExpr]) -> String {
    let arguments: Vec<String> = arguments.iter().map(TypeExpr::text).collect();
    format!("{template}<{}>", arguments.join(", "))
}

/// Whether a type parameter's name is a single capital letter, such as `T`.
pub fn is_type_parameter_name(name: &str) -> bool {
    name.len() == 1 && name.starts_with(|c: char| c.is_ascii_uppercase())
}

/// How many rounds of making instances there can be before the program is
/// taken to ask for them without end, as `Box<T>` holding a `Box<Box<T>>` would.
pub const MAX_ROUNDS: usize = 8;
