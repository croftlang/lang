//! Functions, service operations, translations, commands, factories, policies and constraints.

use super::{ParseResult, Parser};
use crate::ast::{ConstraintDecl, FunctionDecl, FunctionKind, PolicyDecl};
use crate::keyword::Keyword;
use crate::span::Diagnostic;
use crate::token::TokenKind;

impl Parser {
    /// Anything with a signature: a name, parameters, a return type with
    /// constraints, a contract block and a body after `=`. Only the name is
    /// required.
    pub(super) fn parse_function(&mut self) -> ParseResult<FunctionDecl> {
        self.parse_signature(false)
    }

    /// One operation of a service: `fn take(...) = ...`, or
    /// `private fn describe(...) = ...` for one only the service's own
    /// operations can call.
    pub(super) fn parse_service_operation(&mut self) -> ParseResult<FunctionDecl> {
        // A doc comment sits on the first word, which is `private` when there is one.
        let doc = self.doc();
        let is_private = self.check_word("private");

        if is_private {
            self.advance();
        }

        let mut operation = self.parse_signature(true)?;
        operation.doc = doc;
        operation.kind = FunctionKind::Service;
        operation.is_private = is_private;

        Ok(operation)
    }

    /// `private` in front of a function, command, factory, translation or
    /// operation that isn't a service's, where it means nothing.
    pub(super) fn reject_private(&self) -> ParseResult<()> {
        let function = matches!(
            self.peek_nth(1).kind,
            TokenKind::Keyword(
                Keyword::Fn | Keyword::Translation | Keyword::Command | Keyword::Factory
            )
        );

        if !self.check_word("private") || !function {
            return Ok(());
        }

        let message = "only a service's operations can be private";
        Err(Diagnostic::new(message, self.span()))
    }

    /// A function, command, factory, translation or operation. `in_service`
    /// says whether it is a service's operation, which decides what the old
    /// `fn private name` form is told.
    fn parse_signature(&mut self, in_service: bool) -> ParseResult<FunctionDecl> {
        let doc = self.doc();

        // `private` before `fn` was read by the service operation calling this.
        let after_private = in_service
            && (self.position.checked_sub(1))
                .is_some_and(|before| self.tokens[before].kind == private_word());

        let kind = match self.advance().kind {
            TokenKind::Keyword(Keyword::Fn) => FunctionKind::Function,
            TokenKind::Keyword(Keyword::Translation) => FunctionKind::Translation,
            TokenKind::Keyword(Keyword::Command) => FunctionKind::Command,
            TokenKind::Keyword(Keyword::Factory) => FunctionKind::Factory,
            _ => unreachable!("only called on a function keyword"),
        };

        self.reject_private_after_fn(kind, in_service)?;

        let name = self.expect_identifier()?;
        let type_parameters = self.parse_type_parameters()?;

        let mut parameters = if self.check(&TokenKind::LeftParen) {
            Some(self.parse_parameters()?)
        } else {
            None
        };

        let (mut return_type, mut return_constraints) = (None, Vec::new());

        if self.eat(&TokenKind::Colon) {
            return_type = Some(self.parse_type()?);
            return_constraints = self.parse_constraints()?;
        }

        let has_parameters = parameters.as_ref().is_some_and(|all| !all.is_empty());
        let has_brackets = parameters.is_some();

        let word = match kind {
            FunctionKind::Translation => "translation",
            FunctionKind::Command => "command",
            FunctionKind::Factory => "factory",
            _ => "fn",
        };

        let signature = || {
            let private = if after_private { "private " } else { "" };
            let mut text = format!("{private}{word} {}", name.name);

            if has_parameters {
                text.push_str("(...)");
            } else if has_brackets {
                text.push_str("()");
            }

            if let Some(ty) = &return_type {
                text.push_str(&format!(": {}", ty.text()));
            }

            if !return_constraints.is_empty() {
                let constraints: Vec<String> =
                    return_constraints.iter().map(|c| c.text()).collect();
                text.push_str(&format!(" where {}", constraints.join(", ")));
            }

            text
        };

        let (preconditions, calls) = self.parse_contract(parameters.as_mut(), signature)?;

        let body = if self.eat(&TokenKind::Equal) {
            Some(self.parse_expression()?)
        } else {
            None
        };

        Ok(FunctionDecl {
            doc,
            kind,
            name,
            type_parameters,
            parameters,
            return_type,
            return_constraints,
            preconditions,
            calls,
            body,
            is_private: false,
        })
    }

    /// `private` was once written after `fn`, `fn private describe(...)`, so
    /// that form gets an error that shows the new one. `fn private(...)` is
    /// still a function called `private`: only a name after it is the old form.
    fn reject_private_after_fn(&self, kind: FunctionKind, in_service: bool) -> ParseResult<()> {
        let old_form = kind == FunctionKind::Function
            && self.check_word("private")
            && matches!(self.peek_nth(1).kind, TokenKind::Identifier(_));

        if !old_form {
            return Ok(());
        }

        let message = match &self.peek_nth(1).kind {
            TokenKind::Identifier(name) if in_service => {
                format!("`private` comes before `fn`: `private fn {name}`")
            }
            _ => "only a service's operations can be private".to_string(),
        };

        Err(Diagnostic::new(message, self.span()))
    }

    /// `policy DropLootOnDefeat when Room.EnemyDefeated { ... }`
    pub(super) fn parse_policy(&mut self) -> ParseResult<PolicyDecl> {
        let doc = self.doc();

        self.expect_keyword(Keyword::Policy)?;

        let name = self.expect_identifier()?;

        self.expect_word("when")?;

        let event = self.parse_path()?;
        let body = self.parse_block()?;

        Ok(PolicyDecl {
            doc,
            name,
            event,
            body,
        })
    }

    /// `constraint Alive(enemy: Room.Enemy) = enemy.hit_points > 0`
    pub(super) fn parse_constraint(&mut self) -> ParseResult<ConstraintDecl> {
        let doc = self.doc();

        self.expect_keyword(Keyword::Constraint)?;

        let name = self.expect_identifier()?;
        let parameters = self.parse_parameters()?;

        self.expect(&TokenKind::Equal)?;

        let body = self.parse_expression()?;

        Ok(ConstraintDecl {
            doc,
            name,
            parameters,
            body,
        })
    }
}

/// The word `private`, which is a name to the lexer.
fn private_word() -> TokenKind {
    TokenKind::Identifier("private".to_string())
}
