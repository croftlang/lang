//! The constraints after a type, each after `&`, and the old `where` and
//! `each` they replace.

use super::{ParseResult, Parser};
use crate::ast::ConstraintUse;
use crate::keyword::Keyword;
use crate::span::Diagnostic;
use crate::token::TokenKind;

impl Parser {
    /// `& Range(0, MAX_ENEMIES) & Alive`, where each may end with the error
    /// it fails with: `& Overdose(4000) or Overdosed`. Nothing when no `&`
    /// follows. The old `where` gets an error that shows the new form.
    pub(super) fn parse_constraints(&mut self) -> ParseResult<Vec<ConstraintUse>> {
        self.reject_where()?;

        let mut constraints = Vec::new();

        while self.eat(&TokenKind::Ampersand) {
            self.reject_each()?;

            let mut constraint = self.parse_constraint_use()?;

            if self.check_keyword(Keyword::Or) && !self.peek().newline_before {
                self.advance();
                constraint.error = Some(self.parse_or_operand()?);
            }

            constraints.push(constraint);
        }

        Ok(constraints)
    }

    /// The constraints of a type argument, inside the angle brackets:
    /// `Length(0, 8)` in `List<String & Length(0, 8)>`. They can't name an
    /// error with `or`, since nothing is called that could fail with it.
    pub(super) fn parse_argument_constraints(&mut self) -> ParseResult<Vec<ConstraintUse>> {
        self.reject_where()?;

        let mut constraints = Vec::new();

        while self.eat(&TokenKind::Ampersand) {
            self.reject_each()?;
            constraints.push(self.parse_constraint_use()?);

            if self.check_keyword(Keyword::Or) {
                return Err(Diagnostic::new(
                    "a type argument's constraint can't name an error with `or`: put the \
                     constraint after the whole type instead",
                    self.span(),
                ));
            }
        }

        Ok(constraints)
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

    /// The old `where Range(0, 9), Alive` after a type: the constraints
    /// now follow it, each after `&`, so the error shows them that way.
    pub(super) fn reject_where(&mut self) -> ParseResult<()> {
        let named = matches!(self.peek_nth(1).kind, TokenKind::Identifier(_));

        if !self.check_word("where") || !named || self.peek().newline_before {
            return Ok(());
        }

        let span = self.span();

        let message = match self.old_constraints_text() {
            Some(text) => format!(
                "`where` was removed from Croft: constraints follow the type, each after `&`, \
                 as in `Int {text}`"
            ),
            None => "`where` was removed from Croft: constraints follow the type, each after \
                     `&`, as in `Int & Range(0, 9)`"
                .to_string(),
        };

        Err(Diagnostic::new(message, span))
    }

    /// The constraints after an old `where`, written the new way:
    /// `& Range(0, 9) & Alive`. Nothing when they can't be read, or when
    /// one has `each`. Reads nothing, whatever it finds.
    fn old_constraints_text(&mut self) -> Option<String> {
        let start = self.position;
        self.advance();

        let text = self.old_constraints();

        self.position = start;
        text
    }

    /// The constraints of an old `where` list, from the first one's name.
    fn old_constraints(&mut self) -> Option<String> {
        let mut written = Vec::new();

        loop {
            if self.check_word("each") {
                return None;
            }

            let constraint = self.parse_constraint_use().ok()?;
            written.push(format!("& {}", constraint.text()));

            let next = &self.peek_nth(1).kind;
            let capital = matches!(next, TokenKind::Identifier(name) if name.starts_with(|c: char| c.is_ascii_uppercase()));

            if !self.check(&TokenKind::Comma) || !capital {
                return Some(written.join(" "));
            }

            self.advance();
        }
    }

    /// The old `each Alive`, a rule for every item of a list: it now goes
    /// on the item type, `List<Enemy & Alive>`.
    fn reject_each(&self) -> ParseResult<()> {
        let TokenKind::Identifier(constraint) = &self.peek_nth(1).kind else {
            return Ok(());
        };

        if !self.check_word("each") {
            return Ok(());
        }

        let message = format!(
            "`each` was removed from Croft: a rule for every item goes on the item type, as in \
             `List<Item & {constraint}>`"
        );

        Err(Diagnostic::new(message, self.span()))
    }
}
