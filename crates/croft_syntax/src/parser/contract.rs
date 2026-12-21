//! A contract block: the braces between a signature and its body.

use super::{ParseResult, Parser};
use crate::ast::{CalledPort, Expr, Parameter};
use crate::keyword::Keyword;
use crate::span::Diagnostic;
use crate::token::TokenKind;

/// The keywords only a body's statements start with.
const STATEMENTS: [Keyword; 5] = [
    Keyword::Let,
    Keyword::Loop,
    Keyword::Break,
    Keyword::Spawn,
    Keyword::If,
];

/// What an old `calls { ... }` list gets: port functions are called by name.
pub(super) const CALLS_REMOVED: &str = "`calls` was removed from Croft: call a port function by \
     its name, such as `print(text)`, from a function marked `@io`";

impl Parser {
    /// A contract block, the braces between a signature and its body:
    /// contract lines such as `from != to` and constraints on parameters,
    /// one per line. Left out when empty.
    /// `signature` is the declaration as written up to the braces,
    /// `fn f(...): Int`, for the message given when a body was written
    /// there without `=`.
    pub(super) fn parse_contract(
        &mut self,
        mut parameters: Option<&mut Vec<Parameter>>,
        signature: impl Fn() -> String,
    ) -> ParseResult<(Vec<Expr>, Vec<CalledPort>)> {
        let (mut preconditions, calls) = (Vec::new(), Vec::new());

        if !self.eat(&TokenKind::LeftBrace) {
            return Ok((preconditions, calls));
        }

        let mut lines = 0;

        while !self.eat(&TokenKind::RightBrace) {
            self.reject_uses()?;
            self.reject_statement(lines, &signature)?;
            lines += 1;

            if self.check_word("calls") && self.peek_nth(1).kind == TokenKind::LeftBrace {
                return Err(Diagnostic::new(CALLS_REMOVED, self.span()));
            } else if self.peek_nth(1).kind == TokenKind::Keyword(Keyword::Where) {
                self.parse_parameter_constraints(parameters.as_deref_mut())?;
            } else {
                preconditions.push(self.parse_expression()?);
            }

            self.end_item(&TokenKind::RightBrace, "contract lines")?;
        }

        Ok((preconditions, calls))
    }

    /// A statement only a body holds, such as `let` or `x = 1`, means the body
    /// was written straight after the signature without `=`, so the braces
    /// read as the contract block. `lines` counts the contract lines before it.
    fn reject_statement(&self, lines: usize, signature: &impl Fn() -> String) -> ParseResult<()> {
        // An assignment, `total = 1`, or the old `set total = 1`.
        let next = &self.peek_nth(1).kind;
        let assigns = matches!(self.peek().kind, TokenKind::Identifier(_))
            && (*next == TokenKind::Equal
                || self.check_word("set") && matches!(next, TokenKind::Identifier(_)));

        let statement = match &self.peek().kind {
            TokenKind::Keyword(keyword) => STATEMENTS.contains(keyword),
            _ => assigns,
        };

        if !statement {
            return Ok(());
        }

        self.contract_body_error(lines, signature)
    }

    /// The error for a body written straight after the signature without
    /// `=`, which the parser read as the contract block.
    fn contract_body_error(
        &self,
        lines: usize,
        signature: &impl Fn() -> String,
    ) -> ParseResult<()> {
        let block = "`{ ... }` straight after the signature is the contract block, which holds constraints, not a body";
        let signature = signature();

        let message = if lines == 0 {
            format!("{block}: write `{signature} = {{ ... }}`")
        } else {
            format!(
                "{block}: end it before {} and write the body after `=`: `{signature} {{ ... }} = {{ ... }}`",
                self.peek().kind.describe()
            )
        };

        Err(Diagnostic::new(message, self.span()))
    }

    /// The ports a body calls were once listed with `uses`, so the old
    /// word gets the error `calls` gets.
    pub(super) fn reject_uses(&mut self) -> ParseResult<()> {
        if self.check_word("uses") && self.peek_nth(1).kind == TokenKind::LeftBrace {
            return Err(Diagnostic::new(CALLS_REMOVED, self.span()));
        }

        Ok(())
    }

    /// `damage where Range(1, 20)` in a contract: the same constraints as writing
    /// them after the parameter's type, so they are added to the parameter.
    fn parse_parameter_constraints(
        &mut self,
        parameters: Option<&mut Vec<Parameter>>,
    ) -> ParseResult<()> {
        let name = self.expect_identifier()?;
        let constraints = self.parse_constraints()?;
        let parameter =
            parameters.and_then(|all| all.iter_mut().find(|p| p.name.name == name.name));

        match parameter {
            Some(parameter) => {
                parameter.constraints.extend(constraints);
                parameter.named_in_contract.push(name);
            }
            None => {
                let message = format!(
                    "`{}` isn't a parameter, so it can't have constraints here",
                    name.name
                );

                return Err(Diagnostic::new(message, name.span));
            }
        }

        Ok(())
    }
}
