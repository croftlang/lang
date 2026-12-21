//! Literals, names, lambdas (`e -> e.id`, `(total, item) -> total + item`), brackets, and the `native` form.

use super::{ParseResult, Parser};
use crate::ast::{Expr, ExprKind, FieldValue};
use crate::keyword::Keyword;
use crate::span::Diagnostic;
use crate::token::TokenKind;

impl Parser {
    /// What a postfix expression starts with: a literal, a name, a lambda, an
    /// expression in brackets, a block, or a form that starts with a keyword.
    pub(super) fn parse_primary(&mut self) -> ParseResult<Expr> {
        if let Some(removed) = self.removed_statement() {
            return Err(removed);
        }

        let span = self.span();

        let kind = match self.peek().kind.clone() {
            TokenKind::Int(value) => self.literal(ExprKind::Int(value)),
            TokenKind::Float(value) => self.literal(ExprKind::Float(value)),
            TokenKind::String(value) => self.literal(ExprKind::String(value)),
            TokenKind::Interpolated(pieces) => {
                self.advance();
                ExprKind::Interpolated(self.parse_interpolation(pieces)?)
            }
            TokenKind::Keyword(Keyword::True) => self.literal(ExprKind::Bool(true)),
            TokenKind::Keyword(Keyword::False) => self.literal(ExprKind::Bool(false)),
            TokenKind::LeftParen if self.starts_lambda_in_brackets() => {
                self.advance();

                let first = self.expect_identifier()?;

                if self.check(&TokenKind::RightParen) {
                    let message = format!(
                        "a lambda with one parameter is written without brackets: `{} -> ...`",
                        first.name
                    );
                    return Err(Diagnostic::new(message, first.span));
                }

                let mut parameters = vec![first];

                while self.eat(&TokenKind::Comma) {
                    parameters.push(self.expect_identifier()?);
                }

                self.expect(&TokenKind::RightParen)?;
                self.expect(&TokenKind::Arrow)?;

                ExprKind::Lambda(parameters, Box::new(self.parse_expression()?))
            }
            TokenKind::LeftParen => {
                self.advance();

                let inner = self.with_records(true, Self::parse_expression)?;

                self.expect(&TokenKind::RightParen)?;
                return Ok(inner);
            }
            TokenKind::LeftBrace if self.peek_nth(1).kind == TokenKind::DotDot => {
                self.parse_copy()?
            }
            TokenKind::LeftBrace => {
                self.reject_late_spread()?;
                return self.parse_block();
            }
            TokenKind::LeftBracket => self.parse_list_or_map()?,
            TokenKind::Keyword(Keyword::If) => return self.parse_if(),
            TokenKind::Keyword(Keyword::Match) => return self.parse_match(),
            TokenKind::Keyword(Keyword::Loop) => return self.parse_loop(),
            TokenKind::Keyword(Keyword::Break) => self.literal(ExprKind::Break),
            TokenKind::Keyword(Keyword::Spawn) => return self.parse_spawn(),
            TokenKind::Keyword(Keyword::Native) => {
                self.advance();
                let function = self.expect_identifier()?;
                ExprKind::Native(function, self.parse_arguments()?)
            }
            _ if self.is_identifier() && self.peek_nth(1).kind == TokenKind::Arrow => {
                let parameter = self.expect_identifier()?;
                self.advance();
                ExprKind::Lambda(vec![parameter], Box::new(self.parse_expression()?))
            }
            _ if self.is_identifier() => ExprKind::Name(self.expect_identifier()?.name),
            _ => return Err(self.unexpected("an expression")),
        };

        Ok(self.make_expr(kind, span))
    }

    /// `{ ..sailing, ship, cancelled: false }`: a copy of a value with the
    /// fields named after the spread changed. The spread comes first, once,
    /// and each field is named once; `ship` alone means `ship: ship`.
    fn parse_copy(&mut self) -> ParseResult<ExprKind> {
        self.expect(&TokenKind::LeftBrace)?;
        self.expect(&TokenKind::DotDot)?;

        let base = self.with_records(true, Self::parse_expression)?;
        let mut fields: Vec<FieldValue> = Vec::new();

        self.end_item(&TokenKind::RightBrace, "fields")?;

        while !self.eat(&TokenKind::RightBrace) {
            if self.check(&TokenKind::DotDot) {
                let message = format!(
                    "a copy takes everything from one value, so `..` comes once, first: `{{ ..{}, field: value }}`",
                    base.text()
                );

                return Err(Diagnostic::new(message, self.span()));
            }

            let name = self.expect_field_name()?;

            let value = if self.eat(&TokenKind::Colon) {
                Some(self.with_records(true, Self::parse_expression)?)
            } else {
                None
            };

            if fields.iter().any(|field| field.name.name == name.name) {
                let message = format!("`{}` is named twice in this copy", name.name);
                return Err(Diagnostic::new(message, name.span));
            }

            fields.push(FieldValue { name, value });
            self.end_item(&TokenKind::RightBrace, "fields")?;
        }

        Ok(ExprKind::With(Box::new(base), fields))
    }

    /// A copy written with its fields before the spread, `{ ship, ..sailing }`,
    /// which would otherwise read as a block. The spread comes first.
    fn reject_late_spread(&self) -> ParseResult<()> {
        let starts_with_field = matches!(self.peek_nth(1).kind, TokenKind::Identifier(_))
            && matches!(self.peek_nth(2).kind, TokenKind::Comma | TokenKind::Colon);

        if !starts_with_field {
            return Ok(());
        }

        let mut depth = 0;
        let mut offset = 0;

        loop {
            match &self.peek_nth(offset).kind {
                TokenKind::LeftBrace => depth += 1,
                TokenKind::RightBrace if depth == 1 => return Ok(()),
                TokenKind::RightBrace => depth -= 1,
                TokenKind::EndOfFile => return Ok(()),
                TokenKind::DotDot if depth == 1 => break,
                _ => {}
            }

            offset += 1;
        }

        let base = match &self.peek_nth(offset + 1).kind {
            TokenKind::Identifier(name) => name.clone(),
            _ => "value".to_string(),
        };

        let message = format!(
            "in a copy, the spread comes first, before the fields it changes: `{{ ..{base}, ... }}`"
        );

        Err(Diagnostic::new(message, self.peek_nth(offset).span))
    }

    /// Whether the next tokens are `(total, item) ->`: the parameters of a
    /// lambda in brackets, which a lambda with more than one parameter needs.
    /// A single name in brackets before `->` counts too, so that it can be
    /// rejected with the form it should take.
    fn starts_lambda_in_brackets(&self) -> bool {
        let mut offset = 1;

        loop {
            if !matches!(self.peek_nth(offset).kind, TokenKind::Identifier(_)) {
                return false;
            }

            match self.peek_nth(offset + 1).kind {
                TokenKind::Comma => offset += 2,
                TokenKind::RightParen => {
                    return self.peek_nth(offset + 2).kind == TokenKind::Arrow;
                }
                _ => return false,
            }
        }
    }

    /// Reads the literal's token and gives back `kind`.
    fn literal(&mut self, kind: ExprKind) -> ExprKind {
        self.advance();
        kind
    }
}
