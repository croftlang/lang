//! Blocks, statements, guards and `match`.

use super::{ParseResult, Parser};
use crate::ast::{
    Expr, ExprKind, FieldPattern, FieldValue, Identifier, MatchArm, Path, Pattern, Statement,
};
use crate::keyword::Keyword;
use crate::span::Diagnostic;
use crate::token::TokenKind;

/// What an old `calls { ... }` list gets: port functions are called by name.
const CALLS_REMOVED: &str = "`calls` was removed from Croft: call a port function by its name, \
     such as `print(text)`, from a function marked `@io`";

impl Parser {
    /// `{ ... }`: one statement per line, the last line being the result.
    pub(super) fn parse_block(&mut self) -> ParseResult<Expr> {
        let span = self.span();

        self.expect(&TokenKind::LeftBrace)?;

        let statements = self.with_records(true, |parser| {
            let mut statements = Vec::new();

            while !parser.eat(&TokenKind::RightBrace) {
                if parser.check(&TokenKind::EndOfFile) {
                    return Err(parser.unexpected("`}`"));
                }

                statements.push(parser.parse_statement()?);
            }

            Ok(statements)
        })?;

        Ok(self.make_expr(ExprKind::Block(statements), span))
    }

    /// A `let` or `let mut`, with an optional type and constraints, an
    /// assignment, `name = value` or `name.field = value`, or an expression.
    fn parse_statement(&mut self) -> ParseResult<Statement> {
        if self.check_word("set") && matches!(self.peek_nth(1).kind, TokenKind::Identifier(_)) {
            let name = match &self.peek_nth(1).kind {
                TokenKind::Identifier(name) => name.clone(),
                _ => "name".to_string(),
            };

            let message = format!(
                "`set` was removed from Croft: write `{name} = ...`, with `{name}` made `let mut`"
            );

            return Err(Diagnostic::new(message, self.span()));
        }

        if self.check_word("calls") && self.peek_nth(1).kind == TokenKind::LeftBrace {
            return Err(Diagnostic::new(CALLS_REMOVED, self.span()));
        }

        if !self.check_keyword(Keyword::Let) {
            let value = self.parse_expression()?;

            if !self.check(&TokenKind::Equal) || self.peek().newline_before {
                return Ok(Statement::Expr(value));
            }

            return self.parse_assignment(value);
        }

        self.advance();

        let mutable = self.check_word("mut") && !self.peek_nth(1).newline_before;

        if mutable && matches!(self.peek_nth(1).kind, TokenKind::Identifier(_)) {
            self.advance();
        }

        let name = self.expect_identifier()?;

        let ty = if self.eat(&TokenKind::Colon) {
            Some(self.parse_type()?)
        } else {
            None
        };

        let constraints = self.parse_constraints()?;

        self.expect(&TokenKind::Equal)?;

        let value = self.parse_expression()?;

        Ok(Statement::Let {
            mutable,
            name,
            ty,
            constraints,
            value,
        })
    }

    /// `name = value`, or `name.field = value`, which is read as the whole
    /// value with that field changed, `name = { ..name, field: value }`,
    /// so the field's constraints and the value's invariants are checked
    /// on each assignment. `target` is what was written before `=`.
    fn parse_assignment(&mut self, target: Expr) -> ParseResult<Statement> {
        let equals = self.span();

        let Some(path) = target.as_path() else {
            let message = "only a name or one of its fields can be assigned, such as \
                           `total = 0` or `booking.children = 2`";
            return Err(Diagnostic::new(message, equals));
        };

        self.advance();

        let value = self.parse_expression()?;
        let name = path.segments[0].clone();
        let fields = &path.segments[1..];

        Ok(Statement::Set(
            name,
            self.changed_fields(&path, fields, value),
        ))
    }

    /// `value` put into the field `fields` names inside `path`'s first
    /// part: `{ ..booking, children: value }` for `booking.children`, one
    /// copy inside another for each field deeper.
    fn changed_fields(&mut self, path: &Path, fields: &[Identifier], value: Expr) -> Expr {
        let Some((field, deeper)) = fields.split_first() else {
            return value;
        };

        let depth = path.segments.len() - fields.len();
        let base = self.path_expr(&path.segments[..depth]);
        let inner = self.changed_fields(path, deeper, value);
        let span = field.span;

        let changed = FieldValue {
            name: field.clone(),
            value: Some(inner),
        };

        self.make_expr(ExprKind::With(Box::new(base), vec![changed]), span)
    }

    /// `segments` written as an expression: `booking` or `trip.booking`.
    fn path_expr(&mut self, segments: &[Identifier]) -> Expr {
        let (first, rest) = segments.split_first().expect("a name before `.`");
        let mut expr = self.make_expr(ExprKind::Name(first.name.clone()), first.span);

        for field in rest {
            expr = self.make_expr(ExprKind::Field(Box::new(expr), field.clone()), field.span);
        }

        expr
    }

    /// `if condition { ... }`: a guard with no `else`.
    pub(super) fn parse_if(&mut self) -> ParseResult<Expr> {
        let span = self.span();

        self.expect_keyword(Keyword::If)?;

        let condition = self.with_records(false, Self::parse_expression)?;
        let block = self.parse_block()?;
        Ok(self.make_expr(ExprKind::If(Box::new(condition), Box::new(block)), span))
    }

    /// `match kind { Coins(count) -> count * 10 }`
    pub(super) fn parse_match(&mut self) -> ParseResult<Expr> {
        let span = self.span();

        self.expect_keyword(Keyword::Match)?;

        let subject = self.with_records(false, Self::parse_expression)?;

        self.expect(&TokenKind::LeftBrace)?;

        let mut arms = Vec::new();

        while !self.eat(&TokenKind::RightBrace) {
            let pattern = self.parse_pattern()?;

            self.expect(&TokenKind::Arrow)?;

            let value = self.with_records(true, Self::parse_expression)?;
            arms.push(MatchArm { pattern, value });
            self.end_item(&TokenKind::RightBrace, "arms")?;
        }

        Ok(self.make_expr(ExprKind::Match(Box::new(subject), arms), span))
    }

    /// `Coins(count)`, `Item.Gold(amount)`, `None`, a whole number such as
    /// `0`, or a pattern for each field in the brackets, as in
    /// `Err(FileError.NotFound)` or `Some(-1)`.
    fn parse_pattern(&mut self) -> ParseResult<Pattern> {
        self.nested(Self::parse_pattern_inside)
    }

    /// A pattern, read one level deeper than the pattern around it.
    fn parse_pattern_inside(&mut self) -> ParseResult<Pattern> {
        if let Some(number) = self.parse_number_pattern() {
            return Ok(number);
        }

        let path = self.parse_path()?;
        let mut arguments = Vec::new();
        let (mut fields, mut rest) = (None, false);

        if self.eat(&TokenKind::LeftParen) {
            while !self.eat(&TokenKind::RightParen) {
                arguments.push(self.parse_pattern()?);
                self.end_item(&TokenKind::RightParen, "patterns")?;
            }
        } else if self.check(&TokenKind::LeftBrace) {
            let (named, skips_rest) = self.parse_field_patterns()?;
            fields = Some(named);
            rest = skips_rest;
        }

        Ok(Pattern {
            path,
            arguments,
            fields,
            rest,
            number: None,
        })
    }

    /// A whole number written as a pattern, `0`, `-1` or `0x4F`, when one
    /// comes next. Nothing, having read nothing, when it doesn't.
    fn parse_number_pattern(&mut self) -> Option<Pattern> {
        let span = self.span();
        let negative = self.check(&TokenKind::Minus);
        let offset = usize::from(negative);

        let TokenKind::Int(written) = self.peek_nth(offset).kind else {
            return None;
        };

        for _ in 0..=offset {
            self.advance();
        }

        let number = match negative {
            true => -written,
            false => written,
        };

        let text = Identifier {
            name: number.to_string(),
            span,
        };

        Some(Pattern {
            path: Path {
                segments: vec![text],
            },
            arguments: Vec::new(),
            fields: None,
            rest: false,
            number: Some(number),
        })
    }

    /// `{ reason, at: when }`: the fields a pattern names in braces, each
    /// bound to its own name or to the pattern after its `:`, and whether
    /// `..` ends them, skipping the rest.
    fn parse_field_patterns(&mut self) -> ParseResult<(Vec<FieldPattern>, bool)> {
        self.expect(&TokenKind::LeftBrace)?;

        let mut fields = Vec::new();

        while !self.eat(&TokenKind::RightBrace) {
            if self.eat(&TokenKind::DotDot) {
                self.eat(&TokenKind::Comma);

                if !self.eat(&TokenKind::RightBrace) {
                    let message = "`..` goes last in a pattern's braces, after the fields it names";
                    return Err(Diagnostic::new(message, self.span()));
                }

                return Ok((fields, true));
            }

            let name = self.expect_field_name()?;

            let pattern = match self.eat(&TokenKind::Colon) {
                true => self.parse_pattern()?,
                false => Pattern {
                    path: Path {
                        segments: vec![name.clone()],
                    },
                    arguments: Vec::new(),
                    fields: None,
                    rest: false,
                    number: None,
                },
            };

            fields.push(FieldPattern { name, pattern });
            self.end_item(&TokenKind::RightBrace, "fields")?;
        }

        Ok((fields, false))
    }
}
