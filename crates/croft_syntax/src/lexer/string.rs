//! Strings, and the values put in them between `{` and `}`.

use super::Lexer;
use crate::span::{Diagnostic, Span};
use crate::token::{InterpolatedPiece, Token, TokenKind};

impl Lexer<'_> {
    /// Reads a string after its opening `"`, turning escapes such as `\n`
    /// into the characters they stand for. A string can run over several
    /// lines and keeps its text as written, line breaks and all. A string
    /// with values put in it, as in `"Hello, {name}"`, is `Interpolated`.
    pub(crate) fn read_string(&mut self, start: Span) -> Result<TokenKind, Diagnostic> {
        let mut pieces = Vec::new();
        let mut text = String::new();

        loop {
            let here = self.current_span();

            let Some(c) = self.advance() else {
                return Err(Diagnostic::new("unterminated string", start));
            };

            match c {
                '"' => return Ok(finished(pieces, text)),
                '\\' => text.push(self.read_escape()?),
                '{' => {
                    if !text.is_empty() {
                        pieces.push(InterpolatedPiece::Text(std::mem::take(&mut text)));
                    }

                    pieces.push(InterpolatedPiece::Value(self.read_value(here)?));
                }
                c => text.push(c),
            }
        }
    }

    /// Reads what follows a `\` in a string and gives back the character it
    /// stands for.
    fn read_escape(&mut self) -> Result<char, Diagnostic> {
        let at = self.current_span();

        match self.advance() {
            Some('n') => Ok('\n'),
            Some('r') => Ok('\r'),
            Some('t') => Ok('\t'),
            Some(c @ ('"' | '\\' | '{' | '}')) => Ok(c),
            other => {
                let found = other.map(String::from).unwrap_or_default();
                let message = format!("unknown escape `\\{found}`");
                Err(Diagnostic::new(message, at))
            }
        }
    }

    /// Reads the tokens of a value put in a string, after its `{` at `open`,
    /// up to the `}` that closes it: braces inside, such as a record's, pair
    /// up first, and a string inside may have braces of its own. The value
    /// ends on the line its `{` is on, even in a string over several lines.
    fn read_value(&mut self, open: Span) -> Result<Vec<Token>, Diagnostic> {
        let mut tokens = Vec::new();
        let mut depth = 0usize;

        // A comment inside the braces belongs to the string, as written, so
        // it isn't one the formatter places on a line of its own.
        let comments = self.comments.len();

        loop {
            let start_line = self.line;
            let doc = self.skip_whitespace_and_comments();
            let newline_before = self.line > start_line;
            let span = self.current_span();

            if self.line != open.line {
                return Err(unclosed(open));
            }

            let Some(current) = self.advance() else {
                return Err(unclosed(open));
            };

            if current == '}' && depth == 0 {
                if tokens.is_empty() {
                    return Err(Diagnostic::new(
                        "This string's `{}` has nothing in it. To write a `{` itself, write `\\{`.",
                        open,
                    ));
                }

                tokens.push(Token {
                    kind: TokenKind::EndOfFile,
                    span,
                    newline_before,
                    doc: Vec::new(),
                });

                self.comments.truncate(comments);
                return Ok(tokens);
            }

            let kind = self.read_token(current, span).map_err(|error| {
                match error.message.starts_with("unterminated") {
                    true => unclosed(open),
                    false => error,
                }
            })?;

            match kind {
                TokenKind::LeftBrace => depth += 1,
                TokenKind::RightBrace => depth = depth.saturating_sub(1),
                _ => {}
            }

            tokens.push(Token {
                kind,
                span,
                newline_before,
                doc,
            });
        }
    }
}

/// The token for a string read in full: a plain `String` when no value was
/// put in it, else an `Interpolated` string of its pieces.
fn finished(mut pieces: Vec<InterpolatedPiece>, text: String) -> TokenKind {
    if pieces.is_empty() {
        return TokenKind::String(text);
    }

    if !text.is_empty() {
        pieces.push(InterpolatedPiece::Text(text));
    }

    TokenKind::Interpolated(pieces)
}

/// The error for a `{` in a string with no `}` to close it.
fn unclosed(open: Span) -> Diagnostic {
    Diagnostic::new(
        "This string's `{` has no closing `}`. To write a `{` itself, write `\\{`.",
        open,
    )
}
