//! The space between two tokens on the same line.

use croft_syntax::token::{Token, TokenKind};

use crate::roles::{is_name, Role};

/// What to write between the tokens at `previous` and `next`, which sit
/// side by side on one line.
///
/// Words and operators get one space between them. There is none just
/// inside `()` and `[]`, in an empty `{}`, before `,`, `:`, `.` and `?`,
/// after `.`, the `..` of a spread and the `@` of a decorator, after a `-`, `!` or `~` that comes before a value, around type
/// arguments, or before the `(` of a call or parameter list.
pub(crate) fn space_between(
    tokens: &[Token],
    roles: &[Role],
    previous: usize,
    next: usize,
) -> &'static str {
    let before = &tokens[previous].kind;
    let after = &tokens[next].kind;

    if roles[previous] == Role::Unary {
        return "";
    }

    if matches!(
        before,
        TokenKind::LeftParen | TokenKind::LeftBracket | TokenKind::Dot | TokenKind::At
    ) {
        return "";
    }

    // `..sailing` in a copy or an enum, but `.. }` at the end of a pattern.
    if *before == TokenKind::DotDot && *after != TokenKind::RightBrace {
        return "";
    }

    if matches!(
        after,
        TokenKind::Comma
            | TokenKind::Colon
            | TokenKind::Dot
            | TokenKind::Question
            | TokenKind::RightParen
            | TokenKind::RightBracket
    ) {
        return "";
    }

    if roles[next] == Role::TypeBracket {
        return "";
    }

    if roles[previous] == Role::TypeBracket && *before == TokenKind::Less {
        return "";
    }

    let opens_arguments = is_name(tokens, previous)
        || roles[previous] == Role::TypeBracket
        || *before == TokenKind::RightParen;

    if *after == TokenKind::LeftParen && opens_arguments {
        return "";
    }

    if *before == TokenKind::LeftBrace && *after == TokenKind::RightBrace {
        return "";
    }

    " "
}
