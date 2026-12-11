//! Ports, adapters and repositories: where the domain meets the outside
//! world. Channels are here too, since services call them as they do ports.

use super::behaviour::Owner;
use super::{ParseResult, Parser};
use crate::ast::{AdapterDecl, ChannelDecl, FunctionDecl, FunctionKind, PortDecl, RepositoryDecl};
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
            self.end_item(&TokenKind::RightBrace, "operations")?;
        }

        Ok(PortDecl {
            doc,
            name,
            operations,
        })
    }

    /// `adapter SpectrumScreen for Screen { ... }`: fields and operations, like
    /// an aggregate's members, not a body. In a file with a context header line it
    /// can also be a header line, `adapter SpectrumScreen for Screen`, that
    /// claims the rest of the file, as a service can. Which targets use it is
    /// chosen in `croft.toml`.
    pub(super) fn parse_adapter(&mut self, context_braced: bool) -> ParseResult<AdapterDecl> {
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

        let braced = self.eat(&TokenKind::LeftBrace);

        if context_braced && !braced {
            let message = format!(
                "an adapter inside a braced context must be braced too: `adapter {} for {} {{ ... }}`",
                name.name,
                port.text()
            );

            return Err(Diagnostic::new(message, name.span));
        }

        let end = if braced {
            TokenKind::RightBrace
        } else {
            TokenKind::EndOfFile
        };

        let (mut fields, mut operations) = (Vec::new(), Vec::new());

        while !self.check(&end) {
            self.reject_private(Owner::Other)?;

            match self.peek().kind {
                TokenKind::Keyword(Keyword::Fn) => operations.push(self.parse_operation()?),
                // A field may be named like a keyword, `error: Int`.
                TokenKind::Keyword(_) if self.peek_nth(1).kind != TokenKind::Colon => {
                    let message =
                        "an adapter holds only its fields and its operations, each written with `fn`";
                    return Err(Diagnostic::new(message, self.span()));
                }
                TokenKind::EndOfFile => return Err(self.unexpected("`}`")),
                _ => fields.push(self.parse_field()?),
            }

            self.end_item(&end, "operations")?;
        }

        self.advance();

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
        self.reject_private(Owner::Other)?;

        if !self.check_keyword(Keyword::Fn) {
            return Err(self.unexpected("`fn`"));
        }

        let mut operation = self.parse_function(Owner::Other)?;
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
                self.end_item(&TokenKind::RightBrace, "operations")?;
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

    /// `channel Orders: Order where Length(0, 8)`
    pub(super) fn parse_channel(&mut self) -> ParseResult<ChannelDecl> {
        let doc = self.doc();

        self.expect_word("channel")?;

        let name = self.expect_identifier()?;

        self.expect(&TokenKind::Colon)?;

        let item = self.parse_type()?;

        if !self.check_keyword(Keyword::Where) {
            let message = format!(
                "a channel holds a fixed number of values: write how many after its type, as in `channel {}: {} where Length(0, 8)`",
                name.name,
                item.text()
            );

            return Err(Diagnostic::new(message, self.span()));
        }

        let constraints = self.parse_constraints()?;

        Ok(ChannelDecl {
            doc,
            name,
            item,
            constraints,
        })
    }
}
