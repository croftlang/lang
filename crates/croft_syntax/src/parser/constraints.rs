//! `where` clauses and the constraints they apply.

use super::{ParseResult, Parser};
use crate::ast::ConstraintUse;
use crate::keyword::Keyword;
use crate::token::TokenKind;

impl Parser {
    /// `where Length(0, MAX_ENEMIES), each Alive`, where each may end with
    /// the error it fails with: `Overdose(4000) or Overdosed`. A comma
    /// followed by `name:` starts the next parameter or field instead, and
    /// one followed by anything but a name only ends the item, as in
    /// `stock: Int where Range(0, 99),` before `}` or the next member.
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

            if !self.check(&TokenKind::Comma) || !self.constraint_after_comma() {
                return Ok(constraints);
            }

            self.advance();
        }
    }

    /// Whether the comma ahead is followed by another constraint: `each`, or
    /// a name that isn't the next field (`name:`) or a contract line's
    /// parameter (`name where`). On the line after the comma, the name must
    /// be a constraint's, which starts with a capital letter, since a
    /// contract line such as `from != to` can follow there.
    fn constraint_after_comma(&self) -> bool {
        let next = self.peek_nth(1);

        if next.kind == TokenKind::Keyword(Keyword::Each) {
            return true;
        }

        let TokenKind::Identifier(name) = &next.kind else {
            return false;
        };

        if matches!(
            self.peek_nth(2).kind,
            TokenKind::Colon | TokenKind::Keyword(Keyword::Where)
        ) {
            return false;
        }

        !next.newline_before || name.starts_with(|c: char| c.is_ascii_uppercase())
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
