//! Channels: queues of values that tasks pass to each other.

use super::{ParseResult, Parser};
use crate::ast::ChannelDecl;
use crate::keyword::Keyword;
use crate::span::Diagnostic;
use crate::token::TokenKind;

impl Parser {
    /// `channel quotes: Quote where Length(0, 4)`
    pub(super) fn parse_channel(&mut self) -> ParseResult<ChannelDecl> {
        let doc = self.doc();

        self.expect_word("channel")?;

        let name = self.expect_identifier()?;

        if name.name.starts_with(|c: char| c.is_ascii_uppercase()) {
            let message = format!(
                "a channel's name is written in snake_case, as other values are: `channel {}`",
                snake_case(&name.name)
            );

            return Err(Diagnostic::new(message, name.span));
        }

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

/// `name` in snake_case, for a message: `ferry_routes` for `FerryRoutes`.
pub(super) fn snake_case(name: &str) -> String {
    let mut snake = String::new();

    for (index, c) in name.chars().enumerate() {
        if c.is_ascii_uppercase() && index > 0 && !snake.ends_with('_') {
            snake.push('_');
        }

        snake.push(c.to_ascii_lowercase());
    }

    snake.replace('-', "_")
}
