//! Expressions, statements and patterns.

use super::{ConstraintUse, Identifier, Path, TypeExpr};
use crate::span::{SourceId, Span};
use crate::token::FormatCodes;

/// An expression, where it was written, and its id.
#[derive(Debug, Clone, PartialEq)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
    /// Tells this expression apart from every other in the program, so later
    /// passes can record facts about it, such as its type.
    pub id: ExprId,
}

/// The id of an expression: its source file and the order the parser made it in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ExprId {
    pub source: SourceId,
    pub index: u32,
}

/// What kind of expression it is.
#[derive(Debug, Clone, PartialEq)]
pub enum ExprKind {
    Int(i64),
    /// As written, such as `2.50`.
    Float(String),
    /// `["sword": 3, "key": 1]`, or `[:]` when empty.
    Map(Vec<(Expr, Expr)>),
    String(String),
    /// A string with values put in it, `"Hello, {name}"`. A string with
    /// none is a plain `String`.
    Interpolated(Vec<InterpolatedPart>),
    Bool(bool),
    Name(String),
    Field(Box<Expr>, Identifier),
    Call(Box<Expr>, Vec<Argument>),
    /// `Position { x: 10, y: 20 }`
    Record(Path, Vec<FieldValue>),
    /// `{ ..start, x: 11 }`: a copy of `start` with the fields named after it changed.
    With(Box<Expr>, Vec<FieldValue>),
    /// `[a, b, c]`, or `[]` for an empty list.
    List(Vec<Expr>),
    Unary(UnaryOp, Box<Expr>),
    Binary(BinaryOp, Box<Expr>, Box<Expr>),
    /// `value or Error`: the error to fail with when `value` fails.
    OrElse(Box<Expr>, Box<Expr>),
    /// `value?`: pass a failure up.
    Try(Box<Expr>),
    Lambda(Vec<Identifier>, Box<Expr>),
    /// A guard: when the condition holds, the block is the result.
    If(Box<Expr>, Box<Expr>),
    Match(Box<Expr>, Vec<MatchArm>),
    /// `loop { ... }`, or `loop (let i: Int & Range(0, 99)) { ... }` with a counter.
    Loop(Option<LoopCounter>, Box<Expr>),
    Break,
    /// `spawn answer(request)`: starts an operation as a task of its own.
    /// Always holds a call.
    Spawn(Box<Expr>),
    Block(Vec<Statement>),
    Native(Identifier, Vec<Argument>),
}

/// One part of a string with values put in it, in the order written.
#[derive(Debug, Clone, PartialEq)]
pub enum InterpolatedPart {
    /// Text, with its escapes turned into the characters they stand for.
    Text(String),
    /// The value written between `{` and `}`: any expression, and the
    /// format codes after its `:`, if any, as in `{energy:.9}`.
    Value(Expr, Option<FormatCodes>),
}

impl InterpolatedPart {
    /// The value put in the string, when this part is one.
    pub fn value(&self) -> Option<&Expr> {
        match self {
            InterpolatedPart::Value(value, _) => Some(value),
            InterpolatedPart::Text(_) => None,
        }
    }

    /// The value put in the string, to change, when this part is one.
    pub fn value_mut(&mut self) -> Option<&mut Expr> {
        match self {
            InterpolatedPart::Value(value, _) => Some(value),
            InterpolatedPart::Text(_) => None,
        }
    }
}

/// A call argument, named (`amount: 100`) or positional.
#[derive(Debug, Clone, PartialEq)]
pub struct Argument {
    pub name: Option<Identifier>,
    pub value: Expr,
}

/// `x: 10`, or just `enemy_id` as shorthand for `enemy_id: enemy_id`.
#[derive(Debug, Clone, PartialEq)]
pub struct FieldValue {
    pub name: Identifier,
    pub value: Option<Expr>,
}

/// The counter of a counted loop: it takes every value its constraints allow, in order.
#[derive(Debug, Clone, PartialEq)]
pub struct LoopCounter {
    pub name: Identifier,
    pub constraints: Vec<ConstraintUse>,
}

/// One step of a code block.
#[derive(Debug, Clone, PartialEq)]
pub enum Statement {
    /// `let name = value`, `let name: Type = value`, or with constraints the
    /// name must keep whatever `set` changes it to:
    /// `let items: List<Int> & Length(0, 200) = []`.
    Let {
        /// Written `let mut`, so it can be assigned.
        mutable: bool,
        name: Identifier,
        ty: Option<TypeExpr>,
        constraints: Vec<ConstraintUse>,
        value: Expr,
    },
    /// `name = value`, which changes a `let mut` name or a module's `let mut`.
    /// A field assignment, `booking.children = 2`, is read as the whole
    /// value with that field changed: `booking = { ..booking, children: 2 }`.
    Set(Identifier, Expr),
    Expr(Expr),
}

/// One arm of a `match`: a pattern and the value it gives back.
#[derive(Debug, Clone, PartialEq)]
pub struct MatchArm {
    pub pattern: Pattern,
    pub value: Expr,
}

/// `Coins(count)`, `Item.Gold(amount)`, `None`, `Err(FileError.NotFound)`,
/// a struct's fields in braces, `Overbooked { requested }`, or a whole
/// number such as `0` or `-1`.
#[derive(Debug, Clone, PartialEq)]
pub struct Pattern {
    /// The variant's name, or for a number the number in decimal, where
    /// it's written, so messages and editors can point at it.
    pub path: Path,
    /// One pattern for each of the variant's fields, in brackets after it.
    /// A plain name there binds the field, unless the field's type has a
    /// variant by that name: `count` in `Coins(count)`, but `NotFound` in
    /// `Err(NotFound)`.
    pub arguments: Vec<Pattern>,
    /// The fields named in braces after it, in the order written, as in
    /// `Booking { adults, vehicles: 0 }`. Nothing when it has no braces.
    pub fields: Option<Vec<FieldPattern>>,
    /// Written with `..` last in its braces, `Booking { vehicles: 0, .. }`,
    /// so the fields it doesn't name are skipped. Without it, braces name
    /// every field.
    pub rest: bool,
    /// The whole number the pattern matches, when it's a number, such as
    /// `0`, `-1` or `0x4F`. A number has nothing in brackets or braces.
    pub number: Option<i64>,
}

impl Pattern {
    /// The name, when the pattern is one plain name with nothing in
    /// brackets or braces after it, such as `count` or `NotFound`.
    pub fn plain_name(&self) -> Option<&Identifier> {
        let has_more = !self.arguments.is_empty() || self.fields.is_some();

        if self.path.segments.len() != 1 || has_more || self.number.is_some() {
            return None;
        }

        self.path.segments.first()
    }
}

/// One field named in a pattern's braces: `reason` in `Blocked { reason }`,
/// which binds the field to its own name, or `reason: why`, which binds it
/// to `why`. After the `:` goes any pattern, as in `cause: NotFound`.
#[derive(Debug, Clone, PartialEq)]
pub struct FieldPattern {
    pub name: Identifier,
    pub pattern: Pattern,
}

/// An operator written before its one operand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    Not,
    Negate,
    /// `~bits`: every bit flipped.
    BitNot,
}

/// An operator written between its two operands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    And,
    Or,
    BitAnd,
    BitOr,
    BitXor,
    ShiftLeft,
    ShiftRight,
}
