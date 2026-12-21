//! Reading and checking the next token.

use super::{ParseResult, Parser};
use crate::ast::Identifier;
use crate::keyword::Keyword;
use crate::span::{Diagnostic, Span};
use crate::token::{Token, TokenKind};

impl Parser {
    /// The next token, without reading it.
    pub(super) fn peek(&self) -> &Token {
        self.peek_nth(0)
    }

    /// The token `offset` places ahead, or `EndOfFile` past the end.
    pub(super) fn peek_nth(&self, offset: usize) -> &Token {
        let index = (self.position + offset).min(self.tokens.len() - 1);
        &self.tokens[index]
    }

    /// Where the next token is.
    pub(super) fn span(&self) -> Span {
        self.peek().span
    }

    /// Reads the next token. It stays at `EndOfFile` once there.
    pub(super) fn advance(&mut self) -> Token {
        let token = self.peek().clone();

        if token.kind != TokenKind::EndOfFile {
            self.position += 1;
        }

        token
    }

    /// Whether the next token is of `kind`.
    pub(super) fn check(&self, kind: &TokenKind) -> bool {
        &self.peek().kind == kind
    }

    /// Whether the next token is `keyword`.
    pub(super) fn check_keyword(&self, keyword: Keyword) -> bool {
        self.check(&TokenKind::Keyword(keyword))
    }

    /// Whether the next token is `word`, a name that is only special in one
    /// place, such as `from` or `for`.
    pub(super) fn check_word(&self, word: &str) -> bool {
        matches!(&self.peek().kind, TokenKind::Identifier(name) if name == word)
    }

    /// Reads the next token if it is of `kind`, and says whether it did.
    pub(super) fn eat(&mut self, kind: &TokenKind) -> bool {
        let matches = self.check(kind);

        if matches {
            self.advance();
        }

        matches
    }

    /// Reads the next token if it is `keyword`, and says whether it did.
    pub(super) fn eat_keyword(&mut self, keyword: Keyword) -> bool {
        self.eat(&TokenKind::Keyword(keyword))
    }

    /// Reads the next token, which must be of `kind`.
    pub(super) fn expect(&mut self, kind: &TokenKind) -> ParseResult<Token> {
        if self.check(kind) {
            return Ok(self.advance());
        }

        Err(self.unexpected(&kind.describe()))
    }

    /// Reads the next token, which must be `keyword`.
    pub(super) fn expect_keyword(&mut self, keyword: Keyword) -> ParseResult<Token> {
        self.expect(&TokenKind::Keyword(keyword))
    }

    /// Reads the next token, which must be the name `word`.
    pub(super) fn expect_word(&mut self, word: &str) -> ParseResult<()> {
        if self.check_word(word) {
            self.advance();
            return Ok(());
        }

        Err(self.unexpected(&format!("`{word}`")))
    }

    /// A name. `error` also works as a name, as in `error.code`.
    pub(super) fn expect_identifier(&mut self) -> ParseResult<Identifier> {
        let span = self.span();

        let name = match &self.peek().kind {
            TokenKind::Identifier(name) => name.clone(),
            TokenKind::Keyword(Keyword::Error) => "error".to_string(),
            _ => return Err(self.unexpected("a name")),
        };

        self.advance();

        Ok(Identifier { name, span })
    }

    /// A field's name after `.` or in a record, where a keyword is a name
    /// too: `score.value`, `Score { value: 3 }`.
    pub(super) fn expect_field_name(&mut self) -> ParseResult<Identifier> {
        if let TokenKind::Keyword(keyword) = self.peek().kind {
            let span = self.span();

            self.advance();

            return Ok(Identifier {
                name: keyword.as_str().to_string(),
                span,
            });
        }

        self.expect_identifier()
    }

    /// Whether the next token can be read as a name.
    pub(super) fn is_identifier(&self) -> bool {
        matches!(
            self.peek().kind,
            TokenKind::Identifier(_) | TokenKind::Keyword(Keyword::Error)
        )
    }

    /// The doc comment written directly above the next token.
    pub(super) fn doc(&self) -> Vec<String> {
        self.peek().doc.clone()
    }

    /// Gives the next token `doc`, the comment above the decorators in
    /// front of it, so the declaration it starts keeps its doc.
    pub(super) fn give_doc(&mut self, doc: Vec<String>) {
        if let Some(token) = self.tokens.get_mut(self.position) {
            token.doc = doc;
        }
    }

    /// An error saying what was expected and what the next token is instead.
    pub(super) fn unexpected(&self, expected: &str) -> Diagnostic {
        let found = match &self.peek().kind {
            // The tokens of a value put in a string end where its `}` is.
            TokenKind::EndOfFile if self.reading_value => "`}`".to_string(),
            kind => kind.describe(),
        };

        Diagnostic::new(format!("expected {expected}, found {found}"), self.span())
    }

    /// Ends one item of a list that `close` ends, such as a field in braces:
    /// reads the comma after it, if any. Without one, the next item must
    /// start on a new line, since items on the same line are separated by
    /// commas. `items` names them in the message, unless the next item is
    /// plainly a field (`name:`).
    pub(super) fn end_item(&mut self, close: &TokenKind, items: &str) -> ParseResult<()> {
        if self.eat(&TokenKind::Comma)
            || self.check(close)
            || self.check(&TokenKind::EndOfFile)
            || self.peek().newline_before
        {
            return Ok(());
        }

        let items = if self.is_identifier() && self.peek_nth(1).kind == TokenKind::Colon {
            "fields"
        } else {
            items
        };

        self.missing_comma = Some(self.span());

        let message = match self.line_with_comma() {
            Some(line) => format!("{items} on the same line are separated by commas: `{line}`"),
            None => format!("{items} on the same line are separated by commas"),
        };

        Err(Diagnostic::new(message, self.span()))
    }

    /// The line the next token is on, with a comma written before it, or
    /// nothing when the line is too long to quote.
    fn line_with_comma(&self) -> Option<String> {
        let span = self.span();
        let line = self
            .source
            .lines()
            .nth(span.line.checked_sub(1)? as usize)?;
        let fixed = with_comma_before(line, span.column)?;
        let fixed = fixed.trim();

        (fixed.chars().count() <= 100).then(|| fixed.to_string())
    }

    /// Turns the `>>` ahead into `>`, as if its first `>` had been read.
    pub(super) fn split_shift_right(&mut self) {
        let index = self.position.min(self.tokens.len() - 1);
        self.tokens[index].kind = TokenKind::Greater;
    }
}

/// `line` with a comma after the item that ends before the 1-based character
/// `column`, and one space between it and the item that starts there.
pub(super) fn with_comma_before(line: &str, column: u32) -> Option<String> {
    let start = line.char_indices().nth(column.checked_sub(1)? as usize)?.0;
    let before = line[..start].trim_end();

    Some(format!("{before}, {}", &line[start..]))
}
