//! Turns tokens into a syntax tree.

mod aggregate;
mod arguments;
mod behaviour;
mod block;
mod boundary;
mod constraints;
mod contract;
mod data;
mod domain;
mod expression;
mod file;
mod interpolation;
mod nesting;
mod placement;
mod postfix;
mod primary;
mod repeat;
mod service;
#[cfg(test)]
mod tests;
mod tokens;
mod types;

use crate::ast::{Expr, ExprId, ExprKind, File, Identifier, Path};
use crate::lexer::tokenize;
use crate::span::{Diagnostic, SourceId};
use crate::token::{InterpolatedPiece, Token, TokenKind};
use tokens::with_comma_before;

/// Parses one source file into a syntax tree.
pub fn parse(source: &str, source_id: SourceId) -> Result<File, Diagnostic> {
    let tokens = tokenize(source, source_id)?;
    let dotted_names = dotted_names(&tokens);

    let mut file = Parser::new(source, tokens, source_id).parse_file()?;

    file.dotted_names = dotted_names;

    Ok(file)
}

/// `source` with a comma added wherever two items of a list sit on the same
/// line without one, as in `value Speed { x: Int  y: Int }`, which was how
/// fields were once written. Anything else that doesn't parse is left as it is.
pub fn add_missing_commas(source: &str) -> String {
    let mut source = source.to_string();

    loop {
        let Ok(tokens) = tokenize(&source, SourceId(0)) else {
            return source;
        };

        let mut parser = Parser::new(&source, tokens, SourceId(0));

        if parser.parse_file().is_ok() {
            return source;
        }

        let Some(span) = parser.missing_comma else {
            return source;
        };

        let mut lines: Vec<&str> = source.split('\n').collect();
        let index = span.line as usize - 1;

        let Some(fixed) = lines
            .get(index)
            .and_then(|line| with_comma_before(line, span.column))
        else {
            return source;
        };

        lines[index] = &fixed;
        source = lines.join("\n");
    }
}

/// Every run of names joined by dots in `tokens`, such as `Std.Time.Date`
/// or `hero.health`, in the order written.
fn dotted_names(tokens: &[Token]) -> Vec<Path> {
    let mut names = Vec::new();
    let mut index = 0;

    while index < tokens.len() {
        if let TokenKind::Interpolated(pieces) = &tokens[index].kind {
            for piece in pieces {
                if let InterpolatedPiece::Value(inner, _) = piece {
                    names.extend(dotted_names(inner));
                }
            }
        }

        let mut segments = Vec::new();

        while let Some(TokenKind::Identifier(name)) = tokens.get(index).map(|t| &t.kind) {
            segments.push(Identifier {
                name: name.clone(),
                span: tokens[index].span,
            });

            let dot = tokens.get(index + 1).map(|t| &t.kind);
            let next = tokens.get(index + 2).map(|t| &t.kind);

            if dot != Some(&TokenKind::Dot) || !matches!(next, Some(TokenKind::Identifier(_))) {
                break;
            }

            index += 2;
        }

        if segments.len() > 1 {
            names.push(Path { segments });
        }

        index += 1;
    }

    names
}

/// What a parse step gives back: what it read, or the first error.
type ParseResult<T> = Result<T, Diagnostic>;

/// Reads a file's tokens into a syntax tree.
pub(crate) struct Parser {
    tokens: Vec<Token>,
    position: usize,
    /// False inside an `if` or `match` condition, where `{` starts the block.
    allow_records: bool,
    source_id: SourceId,
    /// The index the next expression's id gets.
    next_expr: u32,
    /// How many levels deep the parser is reading.
    depth: usize,
    /// The deepest level reached since the current measure started.
    deepest: usize,
    /// The text being read, for messages that quote a line of it.
    source: String,
    /// Where an item starts that needed a comma before it, once found.
    missing_comma: Option<crate::span::Span>,
    /// Whether the tokens being read are a value put in a string, which end
    /// at its `}` rather than the end of the file.
    reading_value: bool,
}

impl Parser {
    /// A parser at the start of `tokens`, read from `source`.
    fn new(source: &str, tokens: Vec<Token>, source_id: SourceId) -> Self {
        Parser {
            tokens,
            position: 0,
            allow_records: true,
            source_id,
            next_expr: 0,
            depth: 0,
            deepest: 0,
            source: source.to_string(),
            missing_comma: None,
            reading_value: false,
        }
    }

    /// An expression with the next unused id.
    fn make_expr(&mut self, kind: ExprKind, span: crate::span::Span) -> Expr {
        let id = ExprId {
            source: self.source_id,
            index: self.next_expr,
        };

        self.next_expr += 1;

        Expr { kind, span, id }
    }
}
