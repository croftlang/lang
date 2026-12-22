//! Strings, and the values put in them between `{` and `}`.

use super::Lexer;
use crate::span::{Diagnostic, Span};
use crate::token::{FormatCodes, InterpolatedPiece, Token, TokenKind};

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

                    let (value, codes) = self.read_value(here)?;
                    pieces.push(InterpolatedPiece::Value(value, codes));
                }
                c if !c.is_ascii() => return Err(not_ascii(c, here)),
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
    /// A `:` outside any brackets ends the value and starts its format
    /// codes, as in `{energy:.9}`; one inside them, as in `f(a: 1)` or
    /// `Position { latitude: 1 }`, belongs to the value.
    fn read_value(&mut self, open: Span) -> Result<(Vec<Token>, Option<FormatCodes>), Diagnostic> {
        let mut tokens = Vec::new();
        let mut depth = 0usize;

        // A comment inside the braces belongs to the string, as written, so
        // it isn't one the formatter places on a line of its own.
        let comments = self.comments.len();

        loop {
            let start_line = self.line;
            let doc = self.skip_whitespace_and_comments()?;
            let newline_before = self.line > start_line;
            let span = self.current_span();

            if self.line != open.line {
                return Err(unclosed(open));
            }

            let Some(current) = self.advance() else {
                return Err(unclosed(open));
            };

            let ends = current == '}' || current == ':';

            if ends && depth == 0 {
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

                let codes = match current {
                    ':' => Some(self.read_format_codes(open)?),
                    _ => None,
                };

                return Ok((tokens, codes));
            }

            // A `"` here ends the string, not the value, when the value has
            // no `}`: the text after it is then read as a string of its
            // own, which can run on to a later line. Anything that goes
            // wrong past the value's line means its `{` was never closed.
            let kind = self.read_token(current, span).map_err(|error| {
                let past = error.span.line != open.line;

                match past || error.message.starts_with("unterminated") {
                    true => unclosed(open),
                    false => error,
                }
            })?;

            if self.line != open.line {
                return Err(unclosed(open));
            }

            match kind {
                TokenKind::LeftBrace | TokenKind::LeftParen | TokenKind::LeftBracket => depth += 1,
                TokenKind::RightBrace | TokenKind::RightParen | TokenKind::RightBracket => {
                    depth = depth.saturating_sub(1)
                }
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

impl Lexer<'_> {
    /// Reads the format codes after a value's `:`, as written, up to the `}`
    /// that closes the value its `{` at `open` starts. They end on the same
    /// line, and can't hold a `"`, which would end the string.
    fn read_format_codes(&mut self, open: Span) -> Result<FormatCodes, Diagnostic> {
        let span = self.current_span();
        let mut text = String::new();

        loop {
            match self.peek() {
                None | Some('\n') => return Err(unclosed(open)),
                Some('"') => {
                    return Err(Diagnostic::new(
                        "Format codes can't hold a `\"`, which ends the string. Close the value with `}` first.",
                        self.current_span(),
                    ))
                }
                Some('}') => {
                    self.advance();
                    return Ok(FormatCodes { text, span });
                }
                Some(c) => {
                    self.advance();
                    text.push(c);
                }
            }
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

/// The error for a character in a string that isn't ASCII, such as `é`.
/// Strings hold ASCII only, so every machine can show them; an adapter turns
/// text into a machine's own characters.
fn not_ascii(found: char, at: Span) -> Diagnostic {
    let message = format!(
        "`{found}` (U+{:04X}) isn't an ASCII character, and strings hold ASCII only: write it \
         another way, and let an adapter turn text into the machine's own characters",
        u32::from(found)
    );

    Diagnostic::new(message, at)
}
