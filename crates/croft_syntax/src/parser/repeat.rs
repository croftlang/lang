//! Loops, which run until `break`, or once for each value a counter allows,
//! and `spawn`, which starts an operation as a task.

use super::{ParseResult, Parser};
use crate::ast::{Expr, ExprKind, LoopCounter};
use crate::keyword::Keyword;
use crate::span::Diagnostic;
use crate::token::TokenKind;

impl Parser {
    /// `loop { ... }` or `loop (let i where Range(0, 99)) { ... }`
    pub(super) fn parse_loop(&mut self) -> ParseResult<Expr> {
        let span = self.span();

        self.expect_keyword(Keyword::Loop)?;

        let mut counter = None;

        if self.eat(&TokenKind::LeftParen) {
            self.expect_keyword(Keyword::Let)?;

            let name = self.expect_identifier()?;

            if !self.check_keyword(Keyword::Where) {
                return Err(self.unexpected("`where` and the values to count through"));
            }

            let constraints = self.parse_constraints()?;

            self.expect(&TokenKind::RightParen)?;
            counter = Some(LoopCounter { name, constraints });
        }

        let body = self.parse_block()?;

        Ok(self.make_expr(ExprKind::Loop(counter, Box::new(body)), span))
    }

    /// `spawn answer(request)`: the call of the operation to start as a task.
    pub(super) fn parse_spawn(&mut self) -> ParseResult<Expr> {
        let span = self.span();

        self.expect_keyword(Keyword::Spawn)?;

        let call = self.parse_expression()?;

        if !matches!(call.kind, ExprKind::Call(..)) {
            let message = "`spawn` starts an operation, so write the call after it, as in `spawn answer(request)`";

            return Err(Diagnostic::new(message, call.span));
        }

        Ok(self.make_expr(ExprKind::Spawn(Box::new(call)), span))
    }
}
