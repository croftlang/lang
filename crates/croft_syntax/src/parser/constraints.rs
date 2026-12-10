//! `where` clauses and the constraints they apply.

use super::{ParseResult, Parser};
use crate::ast::ConstraintUse;
use crate::keyword::Keyword;
use crate::token::TokenKind;

impl Parser {
    /// `where Length(0, MAX_ENEMIES), each Alive`, where each may end with
    /// the error it fails with: `Overdose(4000) or Overdosed`. A comma
    /// followed by `name:` starts the next parameter instead.
    pub(super) fn parse_constraints(&mut self) -> ParseResult<Vec<ConstraintUse>> {
        let mut constraints = Vec::new();

        if !self.eat_keyword(Keyword::Where) {
            return Ok(constraints);
        }

        loop {
            let each = self.eat_keyword(Keyword::Each);
            let mut constraint = self.parse_constraint_use()?;
            constraint.each = each;

            if self.check_keyword(Keyword::Or) && !self.peek().newline_before {
                self.advance();
                constraint.error = Some(self.parse_or_operand()?);
            }

            constraints.push(constraint);

            let next_is_constraint = self.check(&TokenKind::Comma)
                && (self.peek_nth(1).kind == TokenKind::Keyword(Keyword::Each)
                    || self.peek_nth(2).kind != TokenKind::Colon);

            if !next_is_constraint {
                return Ok(constraints);
            }

            self.advance();
        }
    }

    /// `Range(1, 20)`, `Range(low: 1, high: 20)` or just `Alive`.
    pub(super) fn parse_constraint_use(&mut self) -> ParseResult<ConstraintUse> {
        let name = self.parse_path()?;
        let mut arguments = Vec::new();
        let mut names = Vec::new();

        if self.check(&TokenKind::LeftParen) && !self.peek().newline_before {
            for argument in self.parse_arguments()? {
                arguments.push(argument.value);
                names.push(argument.name);
            }
        }

        Ok(ConstraintUse {
            each: false,
            name,
            arguments,
            names,
            error: None,
        })
    }
}
