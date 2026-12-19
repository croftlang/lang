//! Whitespace and comments: `//` up to the end of the line, and `/* */`
//! anywhere a space can go. Comments directly above a token are its doc.

use super::Lexer;
use crate::span::Diagnostic;
use crate::token::{Comment, CommentKind};

impl<'a> Lexer<'a> {
    /// Skips whitespace and comments. Returns the comment lines that sit
    /// directly above the next token, with no blank line between. A `/* */`
    /// comment with a line break in it counts as a line break, and one
    /// without counts as a space. A comment that starts after code on its
    /// line belongs to that code, so it's never part of a doc.
    pub(crate) fn skip_whitespace_and_comments(&mut self) -> Result<Vec<String>, Diagnostic> {
        let mut doc = Vec::new();
        let mut last_comment_line = 0;

        // The token before this point is code, unless this is the start of
        // the file.
        let mut after_code = self.offset > 0;

        loop {
            let line = self.current_span().line;

            let lines = match self.peek() {
                Some(c) if c.is_whitespace() => {
                    if c == '\n' {
                        after_code = false;
                    }

                    self.advance();
                    continue;
                }
                Some('/') if self.peek_second() == Some('/') => vec![self.read_comment()],
                Some('/') if self.peek_second() == Some('*') => self.read_block_comment()?,
                _ => break,
            };

            if after_code {
                continue;
            }

            // Comments on the same line or the next carry the doc on.
            if !doc.is_empty() && line > last_comment_line + 1 {
                doc.clear();
            }

            doc.extend(lines);
            last_comment_line = self.current_span().line;
        }

        let next_line = self.current_span().line;

        if !doc.is_empty() && next_line != last_comment_line + 1 {
            doc.clear();
        }

        Ok(doc)
    }

    /// Reads one `//` comment, keeping it as written, and returns its
    /// trimmed text.
    fn read_comment(&mut self) -> String {
        let span = self.current_span();
        let start = self.offset;

        self.advance();
        self.advance();

        let mut text = String::new();

        while let Some(c) = self.peek() {
            if c == '\n' {
                break;
            }

            text.push(c);
            self.advance();
        }

        let written = text.trim_end().to_string();
        let trimmed = written.trim_start().to_string();

        self.comments.push(Comment {
            kind: CommentKind::Line,
            range: start..start + 2 + written.len(),
            text: written,
            span,
        });

        trimmed
    }

    /// Reads one `/* */` comment, keeping it as written, and returns its
    /// lines as a doc. Like C's, it ends at the first `*/`, so another `/*`
    /// inside it is only text.
    fn read_block_comment(&mut self) -> Result<Vec<String>, Diagnostic> {
        let span = self.current_span();
        let start = self.offset;

        self.advance();
        self.advance();

        let mut text = String::new();

        loop {
            match self.advance() {
                Some('*') if self.peek() == Some('/') => {
                    self.advance();
                    break;
                }
                Some(c) => text.push(c),
                None => {
                    return Err(Diagnostic::new(
                        "this comment starts here and never ends: close it with `*/`",
                        span,
                    ))
                }
            }
        }

        let doc = block_comment_doc(&text);

        self.comments.push(Comment {
            kind: CommentKind::Block,
            text,
            span,
            range: start..self.offset,
        });

        Ok(doc)
    }
}

/// The doc lines of a `/* */` comment, given what is between `/*` and `*/`.
/// Extra stars after the `/*`, as in `/** ... */`, are left out, and so is
/// the column of stars on each line when every line after the first starts
/// with one. Each line is trimmed, and blank lines at the start and end are
/// left out.
pub fn block_comment_doc(text: &str) -> Vec<String> {
    let text = text.trim_start_matches('*');
    let mut lines: Vec<&str> = text.lines().collect();

    // A comment ending in a line break, such as one whose `*/` starts a
    // line, has an empty last line that `lines` doesn't give.
    if text.ends_with('\n') {
        lines.push("");
    }

    let starred = lines.len() > 1
        && lines[1..].iter().all(|line| {
            let line = line.trim_start();
            line.is_empty() || line.starts_with('*')
        });

    let mut doc: Vec<String> = lines
        .iter()
        .enumerate()
        .map(|(index, line)| {
            let line = line.trim();

            match index > 0 && starred {
                true => line.strip_prefix('*').unwrap_or(line).trim().to_string(),
                false => line.to_string(),
            }
        })
        .collect();

    while doc.last().is_some_and(String::is_empty) {
        doc.pop();
    }

    let first = doc
        .iter()
        .position(|line| !line.is_empty())
        .unwrap_or(doc.len());

    doc.split_off(first)
}
