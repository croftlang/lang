//! Blocks, statements, guards and `match`.

use super::{ParseResult, Parser};
use crate::ast::{Expr, ExprKind, FieldPattern, Identifier, MatchArm, Path, Pattern, Statement};
use crate::keyword::Keyword;
use crate::token::TokenKind;

impl Parser {
    /// `{ ... }`: one statement per line, the last line being the result.
    pub(super) fn parse_block(&mut self) -> ParseResult<Expr> {
        let span = self.span();

        self.expect(&TokenKind::LeftBrace)?;

        let statements = self.with_records(true, |parser| {
            let mut statements = Vec::new();

            while !parser.eat(&TokenKind::RightBrace) {
                if parser.check(&TokenKind::EndOfFile) {
                    return Err(parser.unexpected("`}`"));
                }

                statements.push(parser.parse_statement()?);
            }

            Ok(statements)
        })?;

        Ok(self.make_expr(ExprKind::Block(statements), span))
    }

    /// A `let`, with an optional type and `where` clause, a `set`, or an expression.
    fn parse_statement(&mut self) -> ParseResult<Statement> {
        let keyword = self.peek().kind.clone();

        if keyword != TokenKind::Keyword(Keyword::Let)
            && keyword != TokenKind::Keyword(Keyword::Set)
        {
            return Ok(Statement::Expr(self.parse_expression()?));
        }

        self.advance();

        let name = self.expect_identifier()?;
        let is_let = keyword == TokenKind::Keyword(Keyword::Let);

        let ty = if is_let && self.eat(&TokenKind::Colon) {
            Some(self.parse_type()?)
        } else {
            None
        };

        let constraints = if is_let {
            self.parse_constraints()?
        } else {
            Vec::new()
        };

        self.expect(&TokenKind::Equal)?;

        let value = self.parse_expression()?;

        if is_let {
            Ok(Statement::Let {
                name,
                ty,
                constraints,
                value,
            })
        } else {
            Ok(Statement::Set(name, value))
        }
    }

    /// `if condition { ... }`: a guard with no `else`.
    pub(super) fn parse_if(&mut self) -> ParseResult<Expr> {
        let span = self.span();

        self.expect_keyword(Keyword::If)?;

        let condition = self.with_records(false, Self::parse_expression)?;
        let block = self.parse_block()?;
        Ok(self.make_expr(ExprKind::If(Box::new(condition), Box::new(block)), span))
    }

    /// `match kind { Coins(count) -> count * 10 }`
    pub(super) fn parse_match(&mut self) -> ParseResult<Expr> {
        let span = self.span();

        self.expect_keyword(Keyword::Match)?;

        let subject = self.with_records(false, Self::parse_expression)?;

        self.expect(&TokenKind::LeftBrace)?;

        let mut arms = Vec::new();

        while !self.eat(&TokenKind::RightBrace) {
            let pattern = self.parse_pattern()?;

            self.expect(&TokenKind::Arrow)?;

            let value = self.with_records(true, Self::parse_expression)?;
            arms.push(MatchArm { pattern, value });
            self.end_item(&TokenKind::RightBrace, "arms")?;
        }

        Ok(self.make_expr(ExprKind::Match(Box::new(subject), arms), span))
    }

    /// `Coins(count)`, `Item.Gold(amount)`, `None`, a whole number such as
    /// `0`, or a pattern for each field in the brackets, as in
    /// `Err(FileError.NotFound)` or `Some(-1)`.
    fn parse_pattern(&mut self) -> ParseResult<Pattern> {
        self.nested(Self::parse_pattern_inside)
    }

    /// A pattern, read one level deeper than the pattern around it.
    fn parse_pattern_inside(&mut self) -> ParseResult<Pattern> {
        if let Some(number) = self.parse_number_pattern() {
            return Ok(number);
        }

        let path = self.parse_path()?;
        let mut arguments = Vec::new();
        let mut fields = None;

        if self.eat(&TokenKind::LeftParen) {
            while !self.eat(&TokenKind::RightParen) {
                arguments.push(self.parse_pattern()?);
                self.end_item(&TokenKind::RightParen, "patterns")?;
            }
        } else if self.check(&TokenKind::LeftBrace) {
            fields = Some(self.parse_field_patterns()?);
        }

        Ok(Pattern {
            path,
            arguments,
            fields,
            number: None,
        })
    }

    /// A whole number written as a pattern, `0`, `-1` or `0x4F`, when one
    /// comes next. Nothing, having read nothing, when it doesn't.
    fn parse_number_pattern(&mut self) -> Option<Pattern> {
        let span = self.span();
        let negative = self.check(&TokenKind::Minus);
        let offset = usize::from(negative);

        let TokenKind::Int(written) = self.peek_nth(offset).kind else {
            return None;
        };

        for _ in 0..=offset {
            self.advance();
        }

        let number = match negative {
            true => -written,
            false => written,
        };

        let text = Identifier {
            name: number.to_string(),
            span,
        };

        Some(Pattern {
            path: Path {
                segments: vec![text],
            },
            arguments: Vec::new(),
            fields: None,
            number: Some(number),
        })
    }

    /// `{ reason, at: when }`: the fields a pattern names in braces, each
    /// bound to its own name or to the pattern after its `:`.
    fn parse_field_patterns(&mut self) -> ParseResult<Vec<FieldPattern>> {
        self.expect(&TokenKind::LeftBrace)?;

        let mut fields = Vec::new();

        while !self.eat(&TokenKind::RightBrace) {
            let name = self.expect_field_name()?;

            let pattern = match self.eat(&TokenKind::Colon) {
                true => self.parse_pattern()?,
                false => Pattern {
                    path: Path {
                        segments: vec![name.clone()],
                    },
                    arguments: Vec::new(),
                    fields: None,
                    number: None,
                },
            };

            fields.push(FieldPattern { name, pattern });
            self.end_item(&TokenKind::RightBrace, "fields")?;
        }

        Ok(fields)
    }
}
