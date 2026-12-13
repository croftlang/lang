//! Generics. `value Pair<A, B>` and `fn first<T>` are templates: they are
//! checked and compiled only as instances, such as `Pair<Int, String>` or
//! `first<RoomId>`, made when they are used. Making an instance can lead to
//! another, so checking runs in rounds until no new instance is asked for.
//! Each instance is a copy of its template with the type arguments written
//! in, so it is checked and compiled like anything written by hand. It's
//! added to the context that declares the template, whoever uses it, so its
//! body, fields and constraints mean what they mean there, and each set of
//! type arguments makes one instance for the whole program: `Pair<Int, Int>`
//! is the same type in every context and the domain. Its type arguments are
//! written out in full and may name types the context using it doesn't
//! export.

mod instantiate;
mod renumber;

pub use instantiate::instance_file;

use croft_syntax::ast::TypeExpr;

/// An instance the program needs: the template, where it's declared, and
/// the types written in for its type parameters.
#[derive(Debug, Clone)]
pub struct Request {
    /// The context that declares the template, where the instance is made.
    pub context: String,
    /// The template's name, such as `Pair`.
    pub template: String,
    /// The types written in for the template's type parameters, written out
    /// from `context`.
    pub arguments: Vec<TypeExpr>,
    /// Where the instance that asked for this one is in the program's
    /// instances, or none when code written by hand asked for it.
    pub asked_by: Option<usize>,
    /// How many times the instances that led here asked for a bigger
    /// instance of a template they were made from.
    pub growth: usize,
}

/// Two requests are the same when they make the same instance of the same
/// template, however the type arguments were written.
impl PartialEq for Request {
    fn eq(&self, other: &Request) -> bool {
        self.context == other.context && self.name() == other.name()
    }
}

impl Request {
    /// The instance's name, such as `Pair<Int, String>`.
    pub fn name(&self) -> String {
        instance_name(&self.template, &self.arguments)
    }
}

/// The name of an instance: the template's name with its type arguments,
/// such as `Pair<Int, String>`, and any constraint a type argument has, so
/// `Pair<String where Length(0, 8), Int>` is an instance of its own.
pub fn instance_name(template: &str, arguments: &[TypeExpr]) -> String {
    let wrapped = TypeExpr {
        arguments: arguments.to_vec(),
        ..TypeExpr::named(croft_syntax::ast::Path {
            segments: vec![croft_syntax::ast::Identifier {
                name: template.to_string(),
                span: croft_syntax::Span::default(),
            }],
        })
    };

    wrapped.text()
}

/// Whether a type parameter's name is a single capital letter, such as `T`.
pub fn is_type_parameter_name(name: &str) -> bool {
    name.len() == 1 && name.starts_with(|c: char| c.is_ascii_uppercase())
}

/// How many times instances asking for instances may ask for a bigger
/// instance of a template they were made from before the program is taken to
/// ask for them without end, as `fn grow<T>` calling `grow<Box<T>>` would.
/// Types written by hand never count, however deep they're nested.
pub const MAX_GROWTH: usize = 8;
