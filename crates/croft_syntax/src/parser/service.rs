//! Services: the operations where the program meets the world.

use super::behaviour::Owner;
use super::{ParseResult, Parser};
use crate::ast::{Identifier, ServiceDecl};
use crate::keyword::Keyword;
use crate::span::Diagnostic;
use crate::token::TokenKind;

impl Parser {
    /// A service in braces or as a header line that claims the rest of the
    /// file. It holds its operations, each written with `fn`, its named
    /// signatures, and its `calls`, which may go anywhere among them;
    /// `croft fmt` moves them to the top. An operation or named signature
    /// with `@export` above it can be called by other services.
    pub(super) fn parse_service(&mut self) -> ParseResult<ServiceDecl> {
        let doc = self.doc();

        self.expect_keyword(Keyword::Service)?;

        let name = self.expect_identifier()?;

        self.reject_old_service(&name.name)?;

        let braced = self.eat(&TokenKind::LeftBrace);

        let end = if braced {
            TokenKind::RightBrace
        } else {
            TokenKind::EndOfFile
        };

        let mut service = ServiceDecl {
            doc,
            name,
            exports: Vec::new(),
            calls: Vec::new(),
            operations: Vec::new(),
            signatures: Vec::new(),
        };

        while !self.check(&end) {
            self.parse_service_member(&mut service)?;
            self.end_item(&end, "operations")?;
        }

        self.advance();

        Ok(service)
    }

    /// One of the service's `calls`, or one operation or named signature
    /// with its decorators. `calls` written more than once join.
    fn parse_service_member(&mut self, service: &mut ServiceDecl) -> ParseResult<()> {
        let decorators = self.parse_decorators()?;

        self.reject_uses()?;
        self.reject_private(Owner::Service(&service.name.name))?;

        if self.check_word("export") && self.peek_nth(1).kind == TokenKind::LeftBrace {
            return Err(Diagnostic::new(
                super::file::EXPORT_LIST_REMOVED,
                self.span(),
            ));
        }

        let exported = decorators.iter().find(|d| d.name.name == "export");

        let name = match self.peek().kind {
            TokenKind::Keyword(Keyword::Calls) if exported.is_none() => {
                let calls = self.parse_calls()?;
                service.calls.extend(calls);

                return Ok(());
            }
            TokenKind::Keyword(Keyword::Fn) => self.parse_service_function(service)?,
            TokenKind::Keyword(Keyword::Signature) => {
                let signature = self.parse_signature_declaration()?;
                let name = signature.name.name.clone();
                service.signatures.push(signature);

                name
            }
            TokenKind::EndOfFile => return Err(self.unexpected("`}`")),
            _ => {
                let message =
                    "a service holds its `calls`, its operations, each written with `fn`, and its named signatures";
                return Err(Diagnostic::new(message, self.span()));
            }
        };

        if let Some(export) = exported {
            service.exports.push(Identifier {
                name,
                span: export.name.span,
            });
        }

        Ok(())
    }

    /// One operation of the service, `fn take(...)`, and its name.
    fn parse_service_function(&mut self, service: &mut ServiceDecl) -> ParseResult<String> {
        let operation = self.parse_service_operation(&service.name.name)?;

        if let Some(parameter) = operation.type_parameters.first() {
            let message = "a service's operations can't be generic";
            return Err(Diagnostic::new(message, parameter.span));
        }

        let name = operation.name.name.clone();
        service.operations.push(operation);

        Ok(name)
    }

    /// A service was once one function, `service Play(id: RoomId) = ...`, so
    /// a signature after its name gets an error that shows the new form.
    fn reject_old_service(&self, name: &str) -> ParseResult<()> {
        let signature = matches!(
            self.peek().kind,
            TokenKind::LeftParen | TokenKind::Colon | TokenKind::Less | TokenKind::Equal
        );

        if !signature || self.peek().newline_before {
            return Ok(());
        }

        let message = format!(
            "a service holds its operations: `service {name} {{ fn {}(...) = ... }}`",
            example_operation(name)
        );

        Err(Diagnostic::new(message, self.span()))
    }
}

/// A name for an operation in a message, from the service's own name:
/// `play` for `Play`, `run_turn` for `RunTurn`.
fn example_operation(service: &str) -> String {
    let mut name = String::new();

    for (index, c) in service.chars().enumerate() {
        if c.is_ascii_uppercase() && index > 0 {
            name.push('_');
        }

        name.push(c.to_ascii_lowercase());
    }

    name
}
