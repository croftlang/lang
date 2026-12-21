//! Channels: queues of values that tasks pass to each other.

use super::{ParseResult, Parser};
use crate::ast::{ChannelDecl, TypeExpr};
use crate::span::Diagnostic;
use crate::token::TokenKind;

impl Parser {
    /// `channel quotes: Channel<Quote> & Length(0, 4)`: the message type in
    /// brackets, and how many messages the channel holds after them.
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

        let written = self.parse_type()?;

        self.reject_where()?;

        let [item] = channel_message(&written) else {
            // The old form, `channel lines: String & Length(0, 8)`, wrote
            // the message type alone, with the count after it.
            let count = match self.check(&TokenKind::Ampersand) {
                true => (self.parse_constraints()?.iter())
                    .map(|constraint| format!(" & {}", constraint.text()))
                    .collect(),
                false => " & Length(0, 8)".to_string(),
            };

            let message = format!(
                "a channel names the type of its messages in brackets, as a list does: write \
                 `channel {}: Channel<{}>{count}`",
                name.name,
                sized_message(&written)
            );

            return Err(Diagnostic::new(message, written.path.span()));
        };

        let item = item.clone();

        if !self.check(&TokenKind::Ampersand) {
            let message = format!(
                "a channel holds a fixed number of messages: write how many after its type, as in `channel {}: {} & Length(0, 8)`",
                name.name,
                written.text()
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

/// The message type written in `Channel<T>`, or nothing when `written`
/// isn't a `Channel` with one type in its brackets.
fn channel_message(written: &TypeExpr) -> &[TypeExpr] {
    if written.path.text() != "Channel" || written.number.is_some() {
        return &[];
    }

    match written.arguments.as_slice() {
        [item] => std::slice::from_ref(item),
        _ => &[],
    }
}

/// The message type as written, with the `Length` a `String`, `Bytes`,
/// list, map or set needs added, for a message showing the new form.
fn sized_message(written: &TypeExpr) -> String {
    let most = match written.path.text().rsplit('.').next() {
        Some("String") => 32,
        Some("Bytes") => 64,
        Some("List" | "Map" | "Set") => 16,
        _ => return written.text(),
    };

    format!("{} & Length(0, {most})", written.text())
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
