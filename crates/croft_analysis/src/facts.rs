//! What the checker learned about each expression, kept for code generation.

use std::collections::{HashMap, HashSet};

use croft_syntax::ast::ExprId;
use croft_syntax::Span;

use crate::types::{Resolved, Type};

/// What a name, field access or call refers to.
#[derive(Debug, Clone, PartialEq)]
pub enum Meaning {
    /// A parameter, `let` name, match binding, lambda parameter or loop counter.
    Local,
    Const(Resolved),
    /// An error with no fields used as a value, such as `ExitBlocked`.
    Error(Resolved),
    /// A variant of an enum, or an error it includes: the enum, the variant's
    /// name, and the error when the variant is one.
    Variant(Resolved, String, Option<Resolved>),
    Unit,
    NoneValue,
    /// A function, constraint or service operation declared in Croft.
    Declared(Resolved),
    /// `max`, `Some`, `Range` and the other built-in functions.
    Builtin(String),
    /// `receiver.method(...)` on a port, channel or built-in type.
    Method,
    /// `value.field`.
    Property,
    /// A function or operation named as a value of a signature, such as the
    /// `home` in `answer(request, home)`: the function, then the signature.
    FunctionValue(Resolved, Resolved),
    /// A lambda passed as a value of the signature, which code generation
    /// writes as a function of its own.
    LambdaValue(Resolved),
    /// `handler(request)`: a call to the function a value of the signature
    /// holds.
    CallValue(Resolved),
    /// `next(ctx)`: runs the rest of the chain the body is part of.
    CallNext,
    /// `middleware.run(ctx, last)`: runs a list of a named signature that
    /// takes a `Next` as a chain, the first named signature, ending with
    /// `last`, a value of the second.
    RunChain(Resolved, Resolved),
}

/// What checking learned about each expression, by its id: its type and what it refers to.
#[derive(Debug, Default)]
pub struct Facts {
    pub types: HashMap<ExprId, Type>,
    /// Every operation a `spawn` starts, so code generation writes it as a
    /// task too.
    pub spawned: HashSet<Resolved>,
    /// Every operation a task can be running when it has to pause or wait:
    /// each one `spawn` starts, and each one they call that uses a port or
    /// a channel or calls another such operation. Code generation writes
    /// each as a step too, so a task can pause inside it.
    pub stepped: HashSet<Resolved>,
    /// How many values each channel holds at once, from its `Length`.
    pub channels: HashMap<Resolved, u16>,
    /// Every function or operation named as a value of a signature, so code
    /// generation keeps the sizes its declaration gives it.
    pub function_values: HashSet<Resolved>,
    /// Each function that can run through a value of a named signature, for
    /// the stack the program needs: the function whose frame it runs above,
    /// the function, and the functions in between, whose parameter it was
    /// passed through.
    pub through: Vec<ThroughCall>,
    /// Each list run as a chain whose items are known, by where it's
    /// written: every list it can be, each as the functions in it in order,
    /// for the stack a chain of it can take.
    pub chain_lists: HashMap<ExprId, Vec<Vec<Resolved>>>,
    /// Every constant in the order the program sets them as it starts:
    /// each after the constants its value and constraints read, through
    /// any functions they call, and otherwise by context and name.
    pub constant_order: Vec<Resolved>,
    /// The most declarations one call leads through, one after another,
    /// such as 3 for `a` calling `b` calling `c`. Codegen works sizes out
    /// in rounds, one more for each, so it waits this many before giving up.
    pub call_depth: usize,
    /// Whether checking with the values in the code left a check to each
    /// target, because it failed on a constant some target sets. Each
    /// target then checks the program again with its own values, even one
    /// that sets none.
    pub left_for_targets: bool,
    /// Each closure, a lambda given as a value that reads names from around
    /// it, by the lambda: those names and their types, in the order it
    /// first reads them. Each is copied into the closure when it's made.
    pub captures: HashMap<ExprId, Vec<(String, Type)>>,
    /// The named signatures a closure is made for anywhere in the program,
    /// whose values hold room for what it copies.
    pub closing: HashSet<Resolved>,
    pub meanings: HashMap<ExprId, Meaning>,
    /// Each assignment to a module's `let mut`, by the id of the value
    /// assigned, with the `let mut` it changes.
    pub module_sets: HashMap<ExprId, Resolved>,
    /// For each target, each port it fills, with the adapter that fills it:
    /// the one its adapters table names, or the standard adapter for its
    /// machine.
    pub bindings: HashMap<String, Vec<(crate::types::Resolved, crate::types::Resolved)>>,
    /// The C each adapter names in its decorator, by its module and name.
    /// A target builds that of the adapters in its `bindings`
    /// (`Program::target_c`).
    pub adapter_c: std::collections::BTreeMap<(String, String), crate::native::AdapterC>,
    /// The type a value was written to have, where that differs from its own,
    /// as with the `Int` in `let price: Decimal<2> = 3`.
    pub wanted: HashMap<ExprId, Type>,
    /// Each name written in the source and the declaration it refers to, for
    /// editors: hover and go to definition.
    pub references: Vec<Reference>,
    /// Each place a local name is bound or used, for editors.
    pub locals: Vec<LocalName>,
    /// Each field, operation or method named after a value, such as the
    /// `player` in `room.player`, and the field names in records, for editors.
    pub members: Vec<Member>,
    /// Each built-in type, function or constraint named, such as the `Int`
    /// and the `Range` in `Int & Range(1, 9)`, for editors.
    pub builtins: Vec<BuiltinName>,
    /// Each context named in front of a name written in full, such as the
    /// `std.files` in `std.files.FileError`, for editors.
    pub contexts: Vec<ContextName>,
    /// Each set of format codes, after a `:` in a string's braces or given
    /// to `format`, and the type of the value they format, for editors.
    pub formats: Vec<FormatCodesUse>,
    /// The name and type of each `let` with a `Length`, and the most that
    /// `Length` allows, which sizes lists, maps and strings as a field's does.
    pub let_lengths: Vec<(String, Type, i64)>,
    /// The most each port operation whose result's `Length` names one of its
    /// parameters, such as `Files.read(path, most)`, is asked to give back
    /// by any call, so code generation can keep room for it.
    pub result_lengths: HashMap<(Resolved, String), i64>,
    /// Each whole-number literal that's a `Float` because one is expected
    /// where it's written, such as the `10` in `let width: Float = 10`, so
    /// a target whose `Float` can't hold it exactly can say so.
    pub whole_floats: Vec<WholeFloat>,
    /// Each built-in `Length` whose most is known, such as `Length(0,
    /// 70000)`, so a target whose `max_length` is less can say so.
    pub lengths: Vec<WrittenLength>,
}

/// A built-in `Length` whose most is known, as written, and where.
#[derive(Debug, Clone, PartialEq)]
pub struct WrittenLength {
    pub span: Span,
    /// The constraint as written, such as `Length(0, MOST_LEGS)` or
    /// `each Length(0, 70000)`.
    pub text: String,
    /// The most it allows, worked out: `70000`.
    pub most: i64,
}

/// A whole-number literal used as a `Float`, and where it's written.
#[derive(Debug, Clone, PartialEq)]
pub struct WholeFloat {
    pub span: Span,
    pub number: i64,
}

/// A function run through a value of a named signature. When `from` passes
/// it to `via`'s first function, which passes it on to the next, and the
/// last calls it, the stack holds `from`, each of `via` and `to` at once. A
/// lambda given as a value is named `lambda_` with its file, line and
/// column, as code generation names its function.
#[derive(Debug, Clone, PartialEq)]
pub struct ThroughCall {
    pub from: Resolved,
    pub to: Resolved,
    pub via: Vec<Resolved>,
    /// When `to` is an item or the end of a list run as a chain, the list:
    /// as many of its items as it holds can be on the stack at once.
    pub chain: Option<ExprId>,
}

/// A built-in type, function or constraint, where it is named.
#[derive(Debug, Clone, PartialEq)]
pub struct BuiltinName {
    pub span: Span,
    pub name: String,
    /// The standard context the name is imported from, when it is one that
    /// two provide, such as `from_hex`.
    pub from: Option<&'static str>,
}

/// Format codes where they're written: the `.9` in `"{energy:.9}"`, or the
/// string given to `format`, quotes and all.
#[derive(Debug, Clone, PartialEq)]
pub struct FormatCodesUse {
    pub span: Span,
    /// How many characters it takes where it's written.
    pub length: usize,
    /// The codes, without quotes.
    pub codes: String,
    /// The type of the value they format.
    pub ty: Type,
}

/// A context named in front of a name written in full: `Ledger` in
/// `Ledger.Counter.add_one()`, or `std.collections` in `std.collections.Map`.
#[derive(Debug, Clone, PartialEq)]
pub struct ContextName {
    /// Where its first part is written.
    pub span: Span,
    /// Its name in full, with every part: `std.collections`.
    pub name: String,
}

/// A name as written, such as the `Play` in `Play.draw`, and what it names.
#[derive(Debug, Clone, PartialEq)]
pub struct Reference {
    pub span: Span,
    pub name: String,
    pub target: Resolved,
}

/// A parameter, `let` name, match binding, lambda parameter or loop counter,
/// where it is bound or used.
#[derive(Debug, Clone, PartialEq)]
pub struct LocalName {
    pub span: Span,
    pub name: String,
    pub ty: Type,
    /// Where the name is bound. `None` for names a body gets without writing
    /// them, such as the ports a service calls.
    pub defined: Option<Span>,
}

impl Facts {
    /// The type of an expression, or `Unknown` when it has none.
    pub fn type_of(&self, id: ExprId) -> &Type {
        self.types.get(&id).unwrap_or(&Type::Unknown)
    }

    /// The type a value is kept as: what it was written to have, or its own.
    pub fn kept_as(&self, id: ExprId) -> &Type {
        self.wanted.get(&id).unwrap_or_else(|| self.type_of(id))
    }

    /// What an expression refers to, when it refers to something.
    pub fn meaning(&self, id: ExprId) -> Option<&Meaning> {
        self.meanings.get(&id)
    }
}

/// A field, port operation or built-in method, where it is used.
#[derive(Debug, Clone, PartialEq)]
pub struct Member {
    pub span: Span,
    pub name: String,
    /// What it belongs to: `Room` for `room.player`, `Screen` for `Screen.clear()`.
    pub receiver: Type,
    /// A field's type, or what a call gives back.
    pub ty: Type,
    pub kind: MemberKind,
    /// Where it is declared. `None` for what the language provides, such as
    /// `text.length()`.
    pub defined: Option<Span>,
}

/// Whether a member is a field, an operation, or the parameter a named
/// argument gives a value for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemberKind {
    Field,
    Operation,
    Parameter,
}
