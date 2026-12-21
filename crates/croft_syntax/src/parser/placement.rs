//! Explains where a declaration belongs when it turns up in the wrong place.
//!
//! A file holds contexts, and a context holds every other declaration.

use super::Parser;
use crate::keyword::Keyword;
use crate::span::Diagnostic;
use crate::token::TokenKind;

/// Declarations written directly in a context.
const CONTEXT_ONLY: [Keyword; 12] = [
    Keyword::Export,
    Keyword::Import,
    Keyword::Value,
    Keyword::Enum,
    Keyword::Error,
    Keyword::Const,
    Keyword::Constraint,
    Keyword::Signature,
    Keyword::Fn,
    Keyword::Service,
    Keyword::Port,
    Keyword::Adapter,
];

impl Parser {
    /// A declaration at the top of a file that belongs inside a context, or
    /// one Croft no longer has.
    pub(super) fn misplaced_in_file(&self) -> Option<Diagnostic> {
        if let Some(removed) = self.removed_declaration() {
            return Some(removed);
        }

        let keyword = self.peeked_keyword()?;

        let message = if CONTEXT_ONLY.contains(&keyword) {
            format!(
                "`{}` is declared inside a context: `context Name {{ ... }}`",
                keyword.as_str()
            )
        } else {
            in_value_only(keyword)?.to_string()
        };

        Some(Diagnostic::new(message, self.span()))
    }

    /// A declaration in a context that belongs inside a value.
    pub(super) fn misplaced_in_context(&self) -> Option<Diagnostic> {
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
