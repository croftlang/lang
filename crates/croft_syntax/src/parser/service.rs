//! Services: the operations where the program meets the world.

use super::behaviour::Owner;
use super::{ParseResult, Parser};
use crate::ast::{CalledPort, Identifier, Path, ServiceDecl};
use crate::keyword::Keyword;
use crate::span::Diagnostic;
use crate::token::TokenKind;

impl Parser {
    /// A service in braces or, in a file with a context header, as a header
    /// line that claims the rest of the file. Its `export`, if any, comes
    /// first, then its `calls`, then its operations, each written with `fn`.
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
        };

        let mut exported = false;

        while !self.check(&end) {
            if self.check_keyword(Keyword::Export) {
                let span = self.span();
                self.advance();

                let paths = self.parse_path_list()?;
                self.add_service_exports(&mut service, exported, paths, span)?;
                exported = true;
                continue;
            }

            self.parse_service_member(&mut service)?;
        }

        self.advance();

        Ok(service)
    }

    /// The service's `calls`, before its first operation, or one operation.
    fn parse_service_member(&mut self, service: &mut ServiceDecl) -> ParseResult<()> {
        self.reject_uses()?;
        self.reject_private(Owner::Service(&service.name.name))?;

        match self.peek().kind {
            TokenKind::Keyword(Keyword::Calls) => {
                let span = self.span();
                let calls = self.parse_calls()?;
                self.add_service_calls(service, calls, span)
            }
            TokenKind::Keyword(Keyword::Fn) => self.parse_service_function(service),
            TokenKind::EndOfFile => Err(self.unexpected("`}`")),
            _ => {
                let message =
                    "a service holds its `export`, its `calls` and its operations, each written with `fn`";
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

    /// Adds `calls` to the service, which lists them once, before its operations.
    fn add_service_calls(
        &mut self,
        service: &mut ServiceDecl,
        calls: Vec<CalledPort>,
        span: crate::span::Span,
    ) -> ParseResult<()> {
        if !service.operations.is_empty() {
            let message = "a service lists its `calls` before its first operation";
            return Err(Diagnostic::new(message, span));
        }

        if !service.calls.is_empty() {
            let message = format!("`{}` already lists its `calls`", service.name.name);
            return Err(Diagnostic::new(message, span));
        }

        service.calls = calls;

        Ok(())
    }

    /// Adds `export { ... }` to the service, which lists it once, before its
    /// `calls` and operations. `exported` says whether it already has one.
    /// Each name is one of its operations, written as the service names it.
    fn add_service_exports(
        &mut self,
        service: &mut ServiceDecl,
        exported: bool,
        paths: Vec<Path>,
        span: crate::span::Span,
    ) -> ParseResult<()> {
        if !service.calls.is_empty() || !service.operations.is_empty() {
            let message = "a service lists its `export` first, before its `calls` and operations";
            return Err(Diagnostic::new(message, span));
        }

        if exported {
            let message = match paths.first() {
                Some(first) => format!(
                    "`{}` already lists its `export`: put `{}` in it too",
                    service.name.name,
                    first.text()
                ),
                None => format!("`{}` already lists its `export`", service.name.name),
            };

            return Err(Diagnostic::new(message, span));
        }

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
