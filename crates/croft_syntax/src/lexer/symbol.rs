//! Punctuation and operators.

use super::Lexer;
use crate::span::{Diagnostic, Span};
use crate::token::TokenKind;

impl Lexer<'_> {
    /// Reads the next character if it is `expected`, and says whether it did.
    fn advance_if(&mut self, expected: char) -> bool {
        let matches = self.peek() == Some(expected);

        if matches {
            self.advance();
        }

        matches
    }

    /// Reads the rest of the token that starts with `current`.
    pub(super) fn read_token(
        &mut self,
        current: char,
        span: Span,
    ) -> Result<TokenKind, Diagnostic> {
        let kind = match current {
            '{' => TokenKind::LeftBrace,
            '}' => TokenKind::RightBrace,
            '(' => TokenKind::LeftParen,
            ')' => TokenKind::RightParen,
            '[' => TokenKind::LeftBracket,
            ']' => TokenKind::RightBracket,
            ',' => TokenKind::Comma,
            ':' => TokenKind::Colon,
            '.' if self.advance_if('.') => TokenKind::DotDot,
            '.' => TokenKind::Dot,
            '+' => TokenKind::Plus,
            '*' if self.peek() == Some('/') => {
                return Err(Diagnostic::new(
                    "this `*/` doesn't close anything, since no `/*` comment is open here",
                    span,
                ))
            }
            '*' => TokenKind::Star,
            '/' => TokenKind::Slash,
            '%' => TokenKind::Percent,
            '?' => TokenKind::Question,
            '@' => TokenKind::At,
            '-' if self.advance_if('>') => TokenKind::Arrow,
            '-' => TokenKind::Minus,
            '<' if self.advance_if('=') => TokenKind::LessEqual,
            '<' if self.advance_if('<') => TokenKind::ShiftLeft,
            '<' => TokenKind::Less,
            '>' if self.advance_if('=') => TokenKind::GreaterEqual,
            '>' if self.advance_if('>') => TokenKind::ShiftRight,
            '>' => TokenKind::Greater,
            '=' if self.advance_if('=') => TokenKind::EqualEqual,
            '=' => TokenKind::Equal,
            '!' if self.advance_if('=') => TokenKind::NotEqual,
            '!' => TokenKind::Not,
            '&' if self.advance_if('&') => TokenKind::And,
            '&' => TokenKind::Ampersand,
            '|' if self.advance_if('|') => TokenKind::Or,
            '|' => TokenKind::Pipe,
            '^' => TokenKind::Caret,
            '~' => TokenKind::Tilde,
            '"' => self.read_string(span)?,
            c if c.is_ascii_digit() => self.read_number(c, span)?,
            c if c.is_alphabetic() || c == '_' => self.read_word(c),
            '`' => {
                return Err(Diagnostic::new(
                    "Croft writes strings in double quotes, and a string can run over \
                     several lines and take values such as `\"Hello, {name}\"`",
                    span,
                ))
            }
            other => {
                return Err(Diagnostic::new(
                    format!("unexpected character `{other}`"),
                    span,
                ))
            }
        };

        Ok(kind)
    }
}
