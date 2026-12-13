//! Services: the operations where the program meets the world.

use super::behaviour::Owner;
use super::{ParseResult, Parser};
use crate::ast::{Identifier, Path, ServiceDecl};
use crate::keyword::Keyword;
use crate::span::Diagnostic;
use crate::token::TokenKind;

impl Parser {
    /// A service in braces or, in a file with a context header, as a header
    /// line that claims the rest of the file. It holds its operations, each
    /// written with `fn`, its named signatures, and its `export` and `calls`,
    /// which may go anywhere among them; `croft fmt` moves them to the top.
    pub(super) fn parse_service(&mut self, context_braced: bool) -> ParseResult<ServiceDecl> {
        let doc = self.doc();

        self.expect_keyword(Keyword::Service)?;

        let name = self.expect_identifier()?;

        self.reject_old_service(&name.name)?;

        let braced = self.eat(&TokenKind::LeftBrace);

        if context_braced && !braced {
            let message = format!(
                "a service inside a braced context must be braced too: `service {} {{ ... }}`",
                name.name
            );

            return Err(Diagnostic::new(message, name.span));
        }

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

    /// One of the service's `export` lists, one of its `calls`, one
    /// operation or one named signature. Lists written more than once join,
    /// as a context's do.
    fn parse_service_member(&mut self, service: &mut ServiceDecl) -> ParseResult<()> {
        self.reject_uses()?;
        self.reject_private(Owner::Service(&service.name.name))?;

        match self.peek().kind {
            TokenKind::Keyword(Keyword::Export) => {
                self.advance();

                let paths = self.parse_path_list()?;
                add_service_exports(service, paths)
            }
            TokenKind::Keyword(Keyword::Calls) => {
                let calls = self.parse_calls()?;
                service.calls.extend(calls);

                Ok(())
            }
            TokenKind::Keyword(Keyword::Fn) => self.parse_service_function(service),
            TokenKind::Keyword(Keyword::Signature) => {
                let signature = self.parse_signature_declaration()?;
                service.signatures.push(signature);

                Ok(())
            }
            TokenKind::EndOfFile => Err(self.unexpected("`}`")),
            _ => {
                let message =
                    "a service holds its `export`, its `calls`, its operations, each written with `fn`, and its named signatures";
                Err(Diagnostic::new(message, self.span()))
            }
        }
    }

    /// One operation of the service, `fn take(...)`.
    fn parse_service_function(&mut self, service: &mut ServiceDecl) -> ParseResult<()> {
        let operation = self.parse_service_operation(&service.name.name)?;

        if let Some(parameter) = operation.type_parameters.first() {
            let message = "a service's operations can't be generic";
            return Err(Diagnostic::new(message, parameter.span));
        }

        service.operations.push(operation);

        Ok(())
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

/// Adds the names in `export { ... }` to the service's exports. Each name
/// is one of its operations or named signatures, written as the service
/// names it.
fn add_service_exports(service: &mut ServiceDecl, paths: Vec<Path>) -> ParseResult<()> {
    for path in paths {
        let [name] = path.segments.as_slice() else {
            let message = format!(
                "a service exports its operations by their own names: `export {{ {} }}`",
                path.last().name
            );

            return Err(Diagnostic::new(message, path.span()));
        };

        service.exports.push(Identifier::clone(name));
    }

    Ok(())
}
