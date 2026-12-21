//! The constraints after a type, each after `&`, and the old `where` and
//! `each` they replace.

use super::{ParseResult, Parser};
use crate::ast::{ConstraintUse, TypeExpr};
use crate::keyword::Keyword;
use crate::span::Diagnostic;
use crate::token::TokenKind;

impl Parser {
    /// `& Range(0, MAX_ENEMIES) & Alive`, where each may end with the error
    /// it fails with: `& Overdose(4000) or Overdosed`. The error ends before
    /// the next `&`, so another constraint can follow it. Nothing when no
    /// `&` follows. The old `where` gets an error that shows the new form.
    pub(super) fn parse_constraints(&mut self) -> ParseResult<Vec<ConstraintUse>> {
        self.parse_constraints_ending(false)
    }

    /// The constraints after a type, as `parse_constraints` reads them. In
    /// angle brackets the error after `or` is one name or value, so it stops
    /// before the `>` that closes them.
    fn parse_constraints_ending(&mut self, in_angles: bool) -> ParseResult<Vec<ConstraintUse>> {
        self.reject_where()?;

        let mut constraints = Vec::new();

        while self.eat(&TokenKind::Ampersand) {
            self.reject_each()?;

            let mut constraint = self.parse_constraint_use()?;

            if self.check_keyword(Keyword::Or) && !self.peek().newline_before {
                self.advance();

                let error = if in_angles {
                    self.parse_unary_operand()?
                } else {
                    self.parse_constraint_error()?
                };

                constraint.error = Some(error);
            }

            constraints.push(constraint);
        }

        Ok(constraints)
    }

    /// The constraints of a type argument, inside the angle brackets:
    /// `Length(0, 8)` in `List<String & Length(0, 8)>`. On a parameter's
    /// list, one can name the error a call fails with when an item breaks
    /// it: `doses: List<Int & Even or OddDose>`.
    pub(super) fn parse_argument_constraints(&mut self) -> ParseResult<Vec<ConstraintUse>> {
        self.parse_constraints_ending(true)
    }

    /// Moves each constraint with `or` on the items of a parameter's list or
    /// set, `List<Int & Even or OddDose>`, onto the parameter, as a check of
    /// each item, since the call is what fails with the error.
    pub(super) fn hoist_item_errors(ty: &mut TypeExpr, constraints: &mut Vec<ConstraintUse>) {
        if !matches!(ty.path.text().as_str(), "List" | "Set") {
            return;
        }

        let Some(item) = ty.arguments.first_mut() else {
            return;
        };

        let (failing, kept) = std::mem::take(&mut item.constraints)
            .into_iter()
            .partition(|constraint| constraint.error.is_some());

        item.constraints = kept;

        let failing: Vec<ConstraintUse> = failing;

        for mut constraint in failing.into_iter().rev() {
            constraint.each = true;
            constraints.insert(0, constraint);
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
