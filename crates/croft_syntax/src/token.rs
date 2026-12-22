//! Tokens and comments, as the lexer reads them.

use crate::keyword::Keyword;
use crate::span::Span;

/// What kind of token it is.
#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    Identifier(String),
    Keyword(Keyword),
    Int(i64),
    /// A number with a fractional part, kept as written so a `Decimal` gets it exactly.
    Float(String),
    String(String),
    /// A string with values put in it, `"Hello, {name}"`. A string with
    /// none is a plain `String`.
    Interpolated(Vec<InterpolatedPiece>),
    LeftBrace,
    RightBrace,
    LeftParen,
    RightParen,
    LeftBracket,
    RightBracket,
    Less,
    Greater,
    LessEqual,
    GreaterEqual,
    EqualEqual,
    NotEqual,
    Equal,
    Arrow,
    Comma,
    Colon,
    Dot,
    /// `..`: everything from a struct, in a copy `{ ..sailing, ship }`, a
    /// pattern `Booking { adults, .. }` or an enum `enum E { ..Overbooked }`.
    DotDot,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    And,
    Or,
    Not,
    Ampersand,
    Pipe,
    Caret,
    Tilde,
    ShiftLeft,
    ShiftRight,
    Question,
    /// `@`, before a decorator's name: `@export`.
    At,
    EndOfFile,
}

impl TokenKind {
    /// How the token is shown in error messages.
    pub fn describe(&self) -> String {
        let symbol = match self {
            TokenKind::Identifier(name) => return format!("`{name}`"),
            TokenKind::Keyword(keyword) => return format!("`{}`", keyword.as_str()),
            TokenKind::Int(value) => return format!("`{value}`"),
            TokenKind::Float(value) => return format!("`{value}`"),
            TokenKind::String(_) | TokenKind::Interpolated(_) => return "a string".to_string(),
            TokenKind::EndOfFile => return "the end of the file".to_string(),
            TokenKind::LeftBrace => "{",
            TokenKind::RightBrace => "}",
            TokenKind::LeftParen => "(",
            TokenKind::RightParen => ")",
            TokenKind::LeftBracket => "[",
            TokenKind::RightBracket => "]",
            TokenKind::Less => "<",
            TokenKind::Greater => ">",
            TokenKind::LessEqual => "<=",
            TokenKind::GreaterEqual => ">=",
            TokenKind::EqualEqual => "==",
            TokenKind::NotEqual => "!=",
            TokenKind::Equal => "=",
            TokenKind::Arrow => "->",
            TokenKind::Comma => ",",
            TokenKind::Colon => ":",
            TokenKind::Dot => ".",
            TokenKind::DotDot => "..",
            TokenKind::Plus => "+",
            TokenKind::Minus => "-",
            TokenKind::Star => "*",
            TokenKind::Slash => "/",
            TokenKind::Percent => "%",
            TokenKind::And => "&&",
            TokenKind::Or => "||",
            TokenKind::Not => "!",
            TokenKind::Ampersand => "&",
            TokenKind::Pipe => "|",
            TokenKind::Caret => "^",
            TokenKind::Tilde => "~",
            TokenKind::ShiftLeft => "<<",
            TokenKind::ShiftRight => ">>",
            TokenKind::Question => "?",
            TokenKind::At => "@",
        };

        format!("`{symbol}`")
    }
}

/// One part of a string with values put in it, in the order written.
#[derive(Debug, Clone, PartialEq)]
pub enum InterpolatedPiece {
    /// Text, with its escapes turned into the characters they stand for.
    Text(String),
    /// The tokens written between a `{` and its `}`, then an `EndOfFile`
    /// token where the `}` or the `:` before format codes is, and the codes
    /// when there are some, as in `{energy:.9}`.
    Value(Vec<Token>, Option<FormatCodes>),
}

/// The format codes written after a `:` in a string's braces, such as the
/// `.9` in `{energy:.9}`: the text between the `:` and the `}`, as written,
/// and where it starts. The compiler reads what they mean.
#[derive(Debug, Clone, PartialEq)]
pub struct FormatCodes {
    pub text: String,
    pub span: Span,
}

/// One token, where it was written, and the comment lines above it.
#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
    /// True when a line break comes between this token and the one before.
    pub newline_before: bool,
    /// Comment lines directly above this token, with no blank line between.
    pub doc: Vec<String>,
}

/// A `//` or `/* */` comment where it was written. The compiler only reads
/// `Token::doc`; the formatter needs every comment.
#[derive(Debug, Clone, PartialEq)]
pub struct Comment {
    /// Which kind of comment it is.
    pub kind: CommentKind,
    /// For a `//` comment, everything after `//` without trailing
    /// whitespace. For a `/* */` comment, everything between `/*` and `*/`,
    /// exactly as written.
    pub text: String,
    /// Where the comment starts.
    pub span: Span,
    /// Where the whole comment is in the source, in bytes, with its
    /// slashes and stars.
    pub range: std::ops::Range<usize>,
}

impl Comment {
    /// The line the comment ends on. Only a `/* */` comment can end on a
    /// later line than it starts on.
    pub fn end_line(&self) -> u32 {
        self.span.line + self.text.matches('\n').count() as u32
    }
}

/// Whether a comment runs to the end of its line or between `/*` and `*/`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommentKind {
    /// `// ...`, up to the end of the line.
    Line,
    /// `/* ... */`, which can sit anywhere a space can and can run over
    /// several lines.
    Block,
}
