//! Explains where a declaration belongs when it turns up in the wrong place.

use super::Parser;
use crate::keyword::Keyword;
use crate::span::Diagnostic;
use crate::token::TokenKind;

impl Parser {
    /// A declaration in a module that belongs somewhere else, or one Croft
    /// no longer has.
    pub(super) fn misplaced_in_file(&self) -> Option<Diagnostic> {
        if let Some(removed) = self.removed_declaration() {
            return Some(removed);
        }

        let message = in_value_only(self.peeked_keyword()?)?;

        Some(Diagnostic::new(message, self.span()))
    }

    /// The next token, when it is a keyword.
    fn peeked_keyword(&self) -> Option<Keyword> {
        match self.peek().kind {
            TokenKind::Keyword(keyword) => Some(keyword),
            _ => None,
        }
    }
}

/// What to say about a declaration that only a value holds.
fn in_value_only(keyword: Keyword) -> Option<&'static str> {
    match keyword {
        Keyword::Invariant => Some("an invariant belongs inside the value it protects"),
        _ => None,
    }
}
