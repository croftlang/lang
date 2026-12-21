//! Functions, service operations, named signatures and constraints.

use super::{ParseResult, Parser};
use crate::ast::{ConstraintDecl, FunctionDecl, FunctionKind};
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

    /// `private` in front of a function or an operation. It once kept a service's operation to its own service,
    /// which its `export` now decides, so it gets an error saying so.
    pub(super) fn reject_private(&self, owner: Owner) -> ParseResult<()> {
        let function = matches!(self.peek_nth(1).kind, TokenKind::Keyword(Keyword::Fn));

        if !self.check_word("private") || !function {
            return Ok(());
        }

        let name = match &self.peek_nth(2).kind {
            TokenKind::Identifier(name) => name.clone(),
            _ => "it".to_string(),
        };

        Err(Diagnostic::new(owner.private_message(&name), self.span()))
    }

    /// A function, port function or named signature. `owner`
    /// decides what the old `fn private name` form is told.
    fn parse_signature(&mut self, owner: Owner) -> ParseResult<FunctionDecl> {
        let doc = self.doc();

        self.expect_keyword(Keyword::Fn)?;

        let kind = FunctionKind::Function;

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

        let word = "fn";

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
            decorators: Vec::new(),
        })
    }

    /// `@signature fn Handler(request: Request): Response`. A named
    /// signature is only a type, so it has no body, and it can't be generic yet.
    pub(super) fn check_named_signature(
        &mut self,
        signature: FunctionDecl,
    ) -> ParseResult<FunctionDecl> {
        if !signature.type_parameters.is_empty() {
            let message = format!(
                "named signature `{}` can't have type parameters yet: write one for each type it's used with",
                signature.name.name
            );

            return Err(Diagnostic::new(message, signature.name.span));
        }

        if signature.parameters.is_none() {
            let message = format!(
                "a named signature lists its parameters, even when it has none: `fn {}()`",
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

/// What a function or operation belongs to, which decides what
/// the old `private` in front of it is told.
#[derive(Clone, Copy)]
pub(super) enum Owner<'a> {
    /// A function of the module with this name.
    Context(&'a str),
}

impl Owner<'_> {
    /// The error for `private` written on `name`, saying what to do now.
    fn private_message(self, name: &str) -> String {
        let (owner, what) = match self {
            Owner::Context("") => {
                return format!(
                    "`private` is gone: the root module's functions are private unless \
                     `@export` is written above them, so drop `private` from `{name}`"
                );
            }
            Owner::Context(context) => (context, "functions"),
        };

        format!(
            "`private` is gone: `{owner}`'s {what} are private unless `@export` is written \
             above them, so drop `private` from `{name}`"
        )
    }
}
