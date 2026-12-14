//! Strings with values put in them: `"Hello, {name}"`.

use super::{ParseResult, Parser};
use crate::ast::{Expr, InterpolatedPart};
use crate::token::{InterpolatedPiece, Token, TokenKind};

impl Parser {
    /// The parts of a string with values put in it, from the pieces its
    /// token holds. Each value is read from its own tokens, as an
    /// expression that ends where its `}` is.
    pub(super) fn parse_interpolation(
        &mut self,
        pieces: Vec<InterpolatedPiece>,
    ) -> ParseResult<Vec<InterpolatedPart>> {
        (pieces.into_iter())
            .map(|piece| match piece {
                InterpolatedPiece::Text(text) => Ok(InterpolatedPart::Text(text)),
                InterpolatedPiece::Value(tokens, codes) => self
                    .parse_interpolated_value(tokens)
                    .map(|value| InterpolatedPart::Value(value, codes)),
            })
            .collect()
    }

    /// The expression made of `tokens`, which end with an `EndOfFile` where
    /// its `}` is. The parser reads them in place of its own for a while, so
    /// expression ids carry on in order and a record may go inside.
    fn parse_interpolated_value(&mut self, tokens: Vec<Token>) -> ParseResult<Expr> {
        let outer_tokens = std::mem::replace(&mut self.tokens, tokens);
        let outer_position = std::mem::replace(&mut self.position, 0);
        let outer_records = std::mem::replace(&mut self.allow_records, true);
        let outer_reading = std::mem::replace(&mut self.reading_value, true);

        let value = self.parse_expression().and_then(|value| {
            if !self.check(&TokenKind::EndOfFile) {
                return Err(self.unexpected("`}`"));
            }

            Ok(value)
        });

        self.tokens = outer_tokens;
        self.position = outer_position;
        self.allow_records = outer_records;
        self.reading_value = outer_reading;

        value
    }
}
