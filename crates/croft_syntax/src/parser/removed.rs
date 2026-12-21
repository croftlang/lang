//! Explains what replaced a construct Croft no longer has, when old code
//! uses one. Its words aren't keywords any more, so each is spotted by the
//! name written after it, where a plain name could never go.

use super::Parser;
use crate::span::Diagnostic;
use crate::token::TokenKind;

/// Each removed declaration, and what to write instead.
const REMOVED_DECLARATIONS: [(&str, &str); 11] = [
    ("context", "start the file with `module name`"),
    (
        "domain",
        "a program starts at the `main` under its target in croft.toml, such as \
         `main = \"snake.Play.play\"`",
    ),
    ("aggregate", "use a `value` and a service"),
    ("entity", "use a `value`"),
    (
        "identity",
        "use a `value` with one field, such as `value RoomId: Int where Range(1, 20)`",
    ),
    ("factory", "use a `fn` that gives back the new value"),
    ("command", "use a `fn` that gives back the changed value"),
    ("event", "call what should happen next from the service"),
    ("policy", "call what it did from the service that needs it"),
    (
        "repository",
        "declare a `port` for what the program saves and loads",
    ),
    ("translation", "use a `fn`"),
];

/// Each removed statement, and what to write instead.
const REMOVED_STATEMENTS: [(&str, &str); 2] = [
    ("issue", "call a `fn` that gives back the changed value"),
    ("emit", "call what should happen next from the service"),
];

impl Parser {
    /// A removed declaration, such as `aggregate Cargo`, where a declaration
    /// goes: the word followed by a name.
    pub(super) fn removed_declaration(&self) -> Option<Diagnostic> {
        self.removed(&REMOVED_DECLARATIONS)
    }

    /// A removed statement, such as `issue Load(...) on cargo`, where an
    /// expression goes: the word followed by a name on the same line.
    pub(super) fn removed_statement(&self) -> Option<Diagnostic> {
        if self.peek_nth(1).newline_before {
            return None;
        }

        self.removed(&REMOVED_STATEMENTS)
    }

    /// The error for the next word when it's one of `removed` and a name
    /// comes after it.
    fn removed(&self, removed: &[(&str, &str)]) -> Option<Diagnostic> {
        let TokenKind::Identifier(word) = &self.peek().kind else {
            return None;
        };

        if !matches!(self.peek_nth(1).kind, TokenKind::Identifier(_)) {
            return None;
        }

        let (word, instead) = removed.iter().find(|(removed, _)| removed == word)?;
        let message = format!("`{word}` was removed from Croft: {instead}");

        Some(Diagnostic::new(message, self.span()))
    }
}
