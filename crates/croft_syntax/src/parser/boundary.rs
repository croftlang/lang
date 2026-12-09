//! Ports, adapters and repositories: where the domain meets the outside world.

use super::{ParseResult, Parser};
use crate::ast::{AdapterDecl, FunctionDecl, FunctionKind, PortDecl, RepositoryDecl};
use crate::keyword::Keyword;
use crate::span::Diagnostic;
use crate::token::TokenKind;

impl Parser {
    /// `port Screen { fn clear(): Unit }`
    pub(super) fn parse_port(&mut self) -> ParseResult<PortDecl> {
        let doc = self.doc();

        self.expect_keyword(Keyword::Port)?;

        let name = self.expect_identifier()?;

        self.expect(&TokenKind::LeftBrace)?;

        let mut operations = Vec::new();

        while !self.eat(&TokenKind::RightBrace) {
            operations.push(self.parse_operation()?);
        }

        Ok(PortDecl {
            doc,
            name,
            operations,
        })
    }

    /// `adapter SpectrumScreen for Screen { ... }`: fields and operations, like
    /// an aggregate's members, not a body. Which targets use it is chosen in
    /// `croft.toml`.
    pub(super) fn parse_adapter(&mut self) -> ParseResult<AdapterDecl> {
        let doc = self.doc();

        self.expect_keyword(Keyword::Adapter)?;

        let name = self.expect_identifier()?;

        self.expect_word("for")?;

        let port = self.parse_path()?;

        if self.check(&TokenKind::Equal) {
            let message = format!(
                "an adapter's fields and operations go straight in braces, with no `=`: \
                 `adapter {} for {} {{ ... }}`",
                name.name,
                port.text()
            );

            return Err(Diagnostic::new(message, self.span()));
        }

        self.expect(&TokenKind::LeftBrace)?;

        let (mut fields, mut operations) = (Vec::new(), Vec::new());

        while !self.eat(&TokenKind::RightBrace) {
            self.reject_private()?;

            if self.check_keyword(Keyword::Fn) {
                operations.push(self.parse_operation()?);
            } else {
                fields.push(self.parse_field()?);
            }
        }

        Ok(AdapterDecl {
            doc,
            name,
            port,
            fields,
            operations,
        })
    }

    /// An operation of a port, adapter or repository, written with `fn`.
    fn parse_operation(&mut self) -> ParseResult<FunctionDecl> {
        self.reject_private()?;

        if !self.check_keyword(Keyword::Fn) {
            return Err(self.unexpected("`fn`"));
        }

        let mut operation = self.parse_function()?;
        operation.kind = FunctionKind::Operation;

        Ok(operation)
    }

    /// `repository Rooms for Room`, or with operations of its own:
    /// `repository Rooms for Room { fn find(id: RoomId): ... }`
    pub(super) fn parse_repository(&mut self) -> ParseResult<RepositoryDecl> {
        let doc = self.doc();

        self.expect_keyword(Keyword::Repository)?;

        let name = self.expect_identifier()?;

        self.expect_word("for")?;

        let aggregate = self.parse_path()?;

        if self.check_word("in") && !self.peek().newline_before {
            let message =
                "a repository's storage is chosen in croft.toml, such as `Rooms = \"FileStorage\"`";
            return Err(Diagnostic::new(message, self.span()));
        }

        let operations = if self.eat(&TokenKind::LeftBrace) {
            let mut operations = Vec::new();

            while !self.eat(&TokenKind::RightBrace) {
                operations.push(self.parse_operation()?);
            }

            Some(operations)
        } else {
            None
        };

        Ok(RepositoryDecl {
            doc,
            name,
            aggregate,
            operations,
        })
    }
}
