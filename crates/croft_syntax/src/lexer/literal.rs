//! Numbers and words.

use super::Lexer;
use crate::keyword::Keyword;
use crate::span::{Diagnostic, Span};
use crate::token::TokenKind;

impl<'a> Lexer<'a> {
    /// Reads a number: decimal, hex after `0x` or binary after `0b`, with `_`
    /// separators allowed, or a `Float` when a `.` and digits follow, or an
    /// exponent: `e` or `E`, perhaps a `+` or `-`, then digits, as in
    /// `1.5e-3` or `1e9`.
    pub(crate) fn read_number(
        &mut self,
        first: char,
        start: Span,
    ) -> Result<TokenKind, Diagnostic> {
        let radix = match (first, self.peek()) {
            ('0', Some('x')) => Some((16, "hex", "0x")),
            ('0', Some('b')) => Some((2, "binary", "0b")),
            _ => None,
        };

        if let Some((radix, name, prefix)) = radix {
            self.advance();

            let digits = self.read_digits(|c| c.is_digit(radix));

            return i64::from_str_radix(&digits, radix)
                .map(TokenKind::Int)
                .map_err(|_| {
                    Diagnostic::new(format!("invalid {name} number `{prefix}{digits}`"), start)
                });
        }

        let mut text = first.to_string() + &self.read_digits(|c| c.is_ascii_digit());
        let is_float =
            self.peek() == Some('.') && self.peek_second().is_some_and(|c| c.is_ascii_digit());

        if is_float {
            self.advance();
            text.push('.');
            text += &self.read_digits(|c| c.is_ascii_digit());
        }

        // An exponent makes a `Float` even with no point, as in `1e9`.
        if let Some(e) = self.peek().filter(|c| matches!(c, 'e' | 'E')) {
            self.advance();
            text.push(e);

            if let Some(sign) = self.peek().filter(|c| matches!(c, '+' | '-')) {
                self.advance();
                text.push(sign);
            }

            let digits = self.read_digits(|c| c.is_ascii_digit());

            if digits.is_empty() {
                let (mantissa, exponent) = text.split_at(text.find(['e', 'E']).unwrap_or(0));

                return Err(Diagnostic::new(
                    format!(
                        "`{text}` needs digits after the `{exponent}`, as in `{mantissa}e3` or `{mantissa}e-3`"
                    ),
                    start,
                ));
            }

            text += &digits;
            return Ok(TokenKind::Float(text));
        }

        if is_float {
            return Ok(TokenKind::Float(text));
        }

        text.parse()
            .map(TokenKind::Int)
            .map_err(|_| Diagnostic::new(format!("number `{text}` is too large"), start))
    }

    /// Reads digits accepted by `is_digit`, skipping `_` separators.
    fn read_digits(&mut self, is_digit: impl Fn(char) -> bool) -> String {
        let mut digits = String::new();

        while let Some(c) = self.peek() {
            if c == '_' {
                self.advance();
            } else if is_digit(c) {
                digits.push(c);
                self.advance();
            } else {
                break;
            }
        }

        digits
    }

    /// Reads a name, or a keyword when the word is reserved.
    pub(crate) fn read_word(&mut self, first: char) -> TokenKind {
        let mut word = first.to_string();

        while let Some(c) = self.peek().filter(|c| c.is_alphanumeric() || *c == '_') {
            word.push(c);
            self.advance();
        }

        match Keyword::from_word(&word) {
            Some(keyword) => TokenKind::Keyword(keyword),
            None => TokenKind::Identifier(word),
        }
    }
}
