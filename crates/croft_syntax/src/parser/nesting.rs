//! The most levels code may nest.
//!
//! Every step after the parser walks the syntax tree by calling itself once
//! per level, so a tree nested thousands of levels deep runs `croft check`
//! and the language server out of stack. The parser stops at
//! [`MOST_NESTING`] levels with an error instead.
//!
//! Brackets, blocks, signs, types and patterns each add a level while they're
//! read. A chain of operators, calls or fields is read in a loop but still
//! builds a tree one level deeper per link, so a chain counts its links on
//! top of the deepest operand it holds.

use super::{ParseResult, Parser};
use crate::span::Diagnostic;
use crate::token::Token;

/// The most levels an expression, type or pattern may nest inside the
/// outermost one.
pub(crate) const MOST_NESTING: usize = 256;

impl Parser {
    /// Runs `parse` one level deeper, failing at the next token when that's
    /// deeper than [`MOST_NESTING`].
    pub(super) fn nested<T>(
        &mut self,
        parse: impl FnOnce(&mut Self) -> ParseResult<T>,
    ) -> ParseResult<T> {
        if self.depth > MOST_NESTING {
            return Err(Diagnostic::new(too_deep(), self.span()));
        }

        self.depth += 1;
        self.deepest = self.deepest.max(self.depth);

        let result = parse(self);

        self.depth -= 1;
        result
    }

    /// Runs `parse` and gives back what it read with how many levels it
    /// nests below the current one.
    pub(super) fn measured<T>(
        &mut self,
        parse: impl FnOnce(&mut Self) -> ParseResult<T>,
    ) -> ParseResult<(T, usize)> {
        let outer = std::mem::replace(&mut self.deepest, self.depth);
        let result = parse(self);
        let height = self.deepest - self.depth;

        self.deepest = self.deepest.max(outer);

        Ok((result?, height))
    }

    /// Notes that a chain of `links` now nests `height` levels below the
    /// current one, failing at the last link when that's too deep. The
    /// message blames the chain when its links make up most of the levels.
    pub(super) fn lengthen_chain(
        &mut self,
        height: usize,
        links: usize,
        link: &Token,
    ) -> ParseResult<()> {
        let level = self.depth.saturating_sub(1) + height;

        if level > MOST_NESTING && links * 2 > level {
            let message = format!(
                "this is nested more than {MOST_NESTING} levels deep, since each {} in a chain adds a level: split the chain into `let` lines",
                link.kind.describe()
            );

            return Err(Diagnostic::new(message, link.span));
        }

        if level > MOST_NESTING {
            return Err(Diagnostic::new(too_deep(), link.span));
        }

        self.deepest = self.deepest.max(self.depth + height);

        Ok(())
    }
}

/// What the parser says about code nested too deep.
fn too_deep() -> String {
    format!(
        "this is nested more than {MOST_NESTING} levels deep: move the inner part into a `let` or a function of its own"
    )
}
