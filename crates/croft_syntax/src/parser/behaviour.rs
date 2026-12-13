//! Functions, service operations, translations, commands, factories, policies and constraints.

use super::{ParseResult, Parser};
use crate::ast::{ConstraintDecl, FunctionDecl, FunctionKind, PolicyDecl};
use crate::keyword::Keyword;
use crate::span::Diagnostic;
use crate::token::TokenKind;

impl Parser {
    /// Anything with a signature: a name, parameters, a return type with
    /// constraints, a contract block and a body after `=`. Only the name is
    /// required. `owner` says what it belongs to, for the message about the
    /// old `private`.
    pub(super) fn parse_function(&mut self, owner: Owner) -> ParseResult<FunctionDecl> {
        self.reject_private(owner)?;
        self.parse_signature(owner)
    }

    /// One operation of the service `service`: `fn take(...) = ...`.
    pub(super) fn parse_service_operation(&mut self, service: &str) -> ParseResult<FunctionDecl> {
        let mut operation = self.parse_function(Owner::Service(service))?;
        operation.kind = FunctionKind::Service;

        Ok(operation)
    }

    /// `private` in front of a function, command, factory, translation or
    /// operation. It once kept a service's operation to its own service,
    /// which its `export` now decides, so it gets an error saying so.
    pub(super) fn reject_private(&self, owner: Owner) -> ParseResult<()> {
        let function = matches!(
            self.peek_nth(1).kind,
            TokenKind::Keyword(
                Keyword::Fn | Keyword::Translation | Keyword::Command | Keyword::Factory
            )
        );

        if !self.check_word("private") || !function {
            return Ok(());
        }

        let name = match &self.peek_nth(2).kind {
            TokenKind::Identifier(name) => name.clone(),
            _ => "it".to_string(),
        };

        Err(Diagnostic::new(owner.private_message(&name), self.span()))
    }

    /// A function, command, factory, translation or operation. `owner`
    /// decides what the old `fn private name` form is told.
    fn parse_signature(&mut self, owner: Owner) -> ParseResult<FunctionDecl> {
        let doc = self.doc();

        let kind = match self.advance().kind {
            TokenKind::Keyword(Keyword::Fn) => FunctionKind::Function,
            TokenKind::Keyword(Keyword::Translation) => FunctionKind::Translation,
            TokenKind::Keyword(Keyword::Command) => FunctionKind::Command,
            TokenKind::Keyword(Keyword::Factory) => FunctionKind::Factory,
            TokenKind::Keyword(Keyword::Signature) => FunctionKind::Signature,
            _ => unreachable!("only called on a function keyword"),
        };

        self.reject_private_after_fn(kind, owner)?;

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
            FunctionKind::Signature => "signature",
            _ => "fn",
        };

        let signature = || {
            let mut text = format!("{word} {}", name.name);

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
        })
    }

    /// `signature Handler(request: Request): Response`, with any ports after
    /// it in a contract block. A signature is only a type, so it has no
    /// body, and it can't be generic yet.
    pub(super) fn parse_signature_declaration(&mut self) -> ParseResult<FunctionDecl> {
        let signature = self.parse_signature(Owner::Other)?;

        if !signature.type_parameters.is_empty() {
            let message = format!(
                "named signature `{}` can't have type parameters yet: write one for each type it's used with",
                signature.name.name
            );

            return Err(Diagnostic::new(message, signature.name.span));
        }

        if signature.parameters.is_none() {
            let message = format!(
                "a named signature lists its parameters, even when it has none: `signature {}()`",
                signature.name.name
            );

            return Err(Diagnostic::new(message, signature.name.span));
        }

        if let Some(body) = &signature.body {
            let message = format!(
                "a named signature is a type, so it has no body: take `= ...` off `{}`, and write a function that fits it to give one",
                signature.name.name
            );

            return Err(Diagnostic::new(message, body.span));
        }

        Ok(signature)
    }

    /// `private` was once also written after `fn`, `fn private describe(...)`,
    /// so that form gets the same error as `private fn`. `fn private(...)` is
    /// still a function called `private`: only a name after it is the old form.
    fn reject_private_after_fn(&self, kind: FunctionKind, owner: Owner) -> ParseResult<()> {
        let old_form = kind == FunctionKind::Function
            && self.check_word("private")
            && matches!(self.peek_nth(1).kind, TokenKind::Identifier(_));

        let (true, TokenKind::Identifier(name)) = (old_form, &self.peek_nth(1).kind) else {
            return Ok(());
        };

        Err(Diagnostic::new(owner.private_message(name), self.span()))
    }

    /// `policy DropLootOnDefeat when Room.EnemyDefeated = { ... }`
    pub(super) fn parse_policy(&mut self) -> ParseResult<PolicyDecl> {
        let doc = self.doc();

        self.expect_keyword(Keyword::Policy)?;

        let name = self.expect_identifier()?;

        self.expect_word("when")?;

        let event = self.parse_path()?;

        // A policy's body was once written straight after its event.
        if self.check(&TokenKind::LeftBrace) {
            let message = format!(
                "a policy's body goes after `=`: `policy {} when {} = {{ ... }}`",
                name.name,
                event.text()
            );

            return Err(Diagnostic::new(message, self.span()));
        }

        self.expect(&TokenKind::Equal)?;

        let body = self.parse_expression()?;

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

/// What a function, command or operation belongs to, which decides what
/// the old `private` in front of it is told.
#[derive(Clone, Copy)]
pub(super) enum Owner<'a> {
    /// An operation of the service with this name.
    Service(&'a str),
    /// A function or translation of the context with this name.
    Context(&'a str),
    /// A command, factory, or an operation of a port, adapter or repository.
    Other,
}

impl Owner<'_> {
    /// The error for `private` written on `name`, saying what to do now.
    fn private_message(self, name: &str) -> String {
        let (owner, what) = match self {
            Owner::Service(service) => (service, "operations"),
            Owner::Context(context) => (context, "functions"),
            Owner::Other => {
                return "`private` is gone, so drop it: a context's or a service's `export` \
                        decides what other code can call"
                    .to_string();
            }
        };

        format!(
            "`private` is gone: `{owner}`'s {what} are private unless its `export` lists \
             them, so drop `private` and leave `{name}` out of `export {{ ... }}`"
        )
    }
}
