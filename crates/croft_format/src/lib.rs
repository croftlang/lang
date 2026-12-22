//! Formatting Croft source files, in one layout with no settings.
//!
//! The formatter keeps every token, comment and line break where it was
//! written, and only changes the space around them: each line is indented
//! by the brackets it is inside, tokens on a line are spaced the same way
//! everywhere, and blank lines are cut to one. It reads tokens rather than
//! the syntax tree, since the tree leaves out brackets, comments and how
//! numbers were written. The only things it moves are the file's first run
//! of imports and each declaration's decorators, which it puts in order
//! (see `imports` and `decorators`).
//!
//! Two items written on one line without a comma between them, as fields
//! once were (`{ x: Int  y: Int }`), get one, since that's the only way the
//! file parses now.
//!
//! A file that does not parse is not formatted. Before giving the result
//! back, the formatter reads it again and checks that it has the same
//! tokens, line breaks and comments as the file it was given.

mod decorators;
mod imports;
mod layout;
mod roles;
mod spacing;
#[cfg(test)]
mod tests;

use croft_syntax::lexer::{tokenize_with_comments, TokenizedSource};
use croft_syntax::token::{InterpolatedPiece, TokenKind};
use croft_syntax::{add_missing_commas, parse, Diagnostic, SourceId, Span};

/// Formats one source file, adding any comma missing between two items on
/// one line. Fails with the parser's error when the file doesn't parse.
pub fn format_source(source: &str) -> Result<String, Diagnostic> {
    let source_id = SourceId(0);
    let source = &add_missing_commas(source);

    parse(source, source_id)?;

    let tokenized = tokenize_with_comments(source, source_id)?;
    let formatted = layout::lay_out(source, &tokenized);

    check_same_program(&tokenized, &formatted)?;

    let formatted = reorder(formatted, imports::order_imports, same_lines)?;

    reorder(formatted, decorators::order_decorators, |before, after| {
        decorators::pieces(before) == decorators::pieces(after)
    })
}

/// `formatted` with one reordering applied by `order`, laid out again and
/// checked. `same` says whether the moved text holds what the text held
/// before.
fn reorder(
    formatted: String,
    order: impl Fn(&str) -> Option<String>,
    same: impl Fn(&str, &str) -> bool,
) -> Result<String, Diagnostic> {
    let Some(ordered) = order(&formatted) else {
        return Ok(formatted);
    };

    if ordered == formatted {
        return Ok(formatted);
    }

    // The text moved, so the tokens are checked against the moved text,
    // and the moved text must hold the same things as before.
    if !same(&formatted, &ordered) {
        return Err(changed(Span::default()));
    }

    let reordered = tokenize_with_comments(&ordered, SourceId(0))?;
    let laid_out = layout::lay_out(&ordered, &reordered);

    check_same_program(&reordered, &laid_out)?;

    Ok(laid_out)
}

/// Checks that the formatted text reads as the same program: the same
/// tokens, the same line breaks between them, the same doc comments and
/// the same comments.
fn check_same_program(before: &TokenizedSource, formatted: &str) -> Result<(), Diagnostic> {
    let end = before
        .tokens
        .last()
        .map_or(Span::default(), |token| token.span);

    let after = tokenize_with_comments(formatted, SourceId(0)).map_err(|_| changed(end))?;

    parse(formatted, SourceId(0)).map_err(|_| changed(end))?;

    if before.tokens.len() != after.tokens.len() {
        return Err(changed(end));
    }

    for (old, new) in before.tokens.iter().zip(&after.tokens) {
        let is_word = matches!(old.kind, TokenKind::Identifier(_) | TokenKind::Keyword(_));
        // The file always ends with a line break, which the parser ignores.
        let is_end = old.kind == TokenKind::EndOfFile;

        if !same_kind(&old.kind, &new.kind)
            || (!is_end && old.newline_before != new.newline_before)
            || (is_word && old.doc != new.doc)
        {
            return Err(changed(old.span));
        }
    }

    let old_comments = (before.comments.iter()).map(|comment| (comment.kind, &comment.text));
    let new_comments = (after.comments.iter()).map(|comment| (comment.kind, &comment.text));

    if !old_comments.eq(new_comments) {
        return Err(changed(end));
    }

    Ok(())
}

/// Whether two texts hold the same lines, in any order, apart from blank
/// lines.
fn same_lines(before: &str, after: &str) -> bool {
    sorted_lines(before) == sorted_lines(after)
}

/// The lines of `text` that aren't blank, sorted.
fn sorted_lines(text: &str) -> Vec<&str> {
    let mut lines: Vec<&str> = (text.lines())
        .filter(|line| !line.trim().is_empty())
        .collect();
    lines.sort_unstable();
    lines
}

/// Whether two tokens are of the same kind with the same value. The tokens
/// of a value put in a string are compared by kind alone, since the string
/// moves when its line is indented again.
fn same_kind(old: &TokenKind, new: &TokenKind) -> bool {
    let (TokenKind::Interpolated(old), TokenKind::Interpolated(new)) = (old, new) else {
        return old == new;
    };

    old.len() == new.len()
        && old.iter().zip(new).all(|pieces| match pieces {
            (InterpolatedPiece::Text(old), InterpolatedPiece::Text(new)) => old == new,
            (
                InterpolatedPiece::Value(old, old_codes),
                InterpolatedPiece::Value(new, new_codes),
            ) => {
                old.len() == new.len()
                    && (old.iter().zip(new)).all(|(old, new)| same_kind(&old.kind, &new.kind))
                    && old_codes.as_ref().map(|codes| &codes.text)
                        == new_codes.as_ref().map(|codes| &codes.text)
            }
            _ => false,
        })
}

/// The error for formatting that would change the program, at `span`.
fn changed(span: Span) -> Diagnostic {
    Diagnostic::new(
        "formatting would change what this file means, so it was left alone; \
         this is a bug in the formatter, please report it",
        span,
    )
}
