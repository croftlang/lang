//! Field access, calls, `?` and struct literals.
//!
//! `.` and `?` carry on across a new line; the others must stay on the same line.

use super::{ParseResult, Parser};
use crate::ast::{Expr, ExprKind, Identifier, Path};
use crate::span::Diagnostic;
use crate::token::TokenKind;

/// What follows an expression: one more link in its chain, or the end of it.
enum Postfix {
    /// A field access, call, `?` or struct literal around the expression.
    Link(ExprKind),
    /// Nothing more, so the expression is finished.
    End(Expr),
}

impl Parser {
    /// Field access, calls, `?` and struct literals after a primary.
    /// Each one makes the tree one level deeper.
    pub(super) fn parse_postfix(&mut self) -> ParseResult<Expr> {
        let (mut value, mut height) = self.measured(Self::parse_primary)?;
        let mut links = 0;

        loop {
            let span = value.span;
            let link = self.peek().clone();

            let (next, link_height) = self.measured(|parser| parser.parse_postfix_link(value))?;

            let kind = match next {
                Postfix::Link(kind) => kind,
                Postfix::End(value) => return Ok(value),
            };

            height = height.max(link_height) + 1;
            links += 1;
            self.lengthen_chain(height, links, &link)?;

            value = self.make_expr(kind, span);
        }
    }

    /// The link after `value`, or `value` back when nothing follows it.
    fn parse_postfix_link(&mut self, value: Expr) -> ParseResult<Postfix> {
        let same_line = !self.peek().newline_before;

        let kind = match self.peek().kind {
            TokenKind::Dot => {
                self.advance();
                ExprKind::Field(Box::new(value), self.expect_field_name()?)
            }
            TokenKind::LeftParen if same_line => {
                ExprKind::Call(Box::new(value), self.parse_arguments()?)
            }
            TokenKind::Question => {
                self.advance();
                ExprKind::Try(Box::new(value))
            }
            TokenKind::Identifier(ref word)
                if word == "with" && same_line && self.peek_nth(1).kind == TokenKind::LeftBrace =>
            {
                return Err(self.with_removed(&value));
            }
            TokenKind::LeftBrace if same_line && self.allow_records => match record_path(&value) {
                Some(path) => ExprKind::Record(path, self.parse_field_values()?),
                None => return Ok(Postfix::End(value)),
            },
            _ => return Ok(Postfix::End(value)),
        };

        Ok(Postfix::Link(kind))
    }
}

impl Parser {
    /// The error for the old `sailing with { ship }`: a changed copy is
    /// now written `{ ..sailing, ship }`, which the message shows with the
    /// fields as written.
    fn with_removed(&mut self, base: &Expr) -> Diagnostic {
        let span = self.span();
        self.advance();

        let copy = match self.parse_field_values() {
            Ok(fields) => {
                let copy = self.make_expr(ExprKind::With(Box::new(base.clone()), fields), span);
                copy.text()
            }
            Err(_) => format!("{{ ..{}, field: value }}", base.text()),
        };

        let message = format!("`with` was removed from Croft: write the changed copy as `{copy}`");

        Diagnostic::new(message, span)
    }
}

/// The path a record literal names, when it ends in a type name: `Room.Enemy`.
fn record_path(value: &Expr) -> Option<Path> {
    let path = expr_to_path(value)?;

    let starts_upper = path
        .last()
        .name
        .starts_with(|c: char| c.is_ascii_uppercase());

    starts_upper.then_some(path)
}

/// The dotted name an expression spells, such as `Room.Enemy`, when it is
/// made only of names and field access.
pub(super) fn expr_to_path(value: &Expr) -> Option<Path> {
    match &value.kind {
        ExprKind::Name(name) => {
            let segment = Identifier {
                name: name.clone(),
                span: value.span,
            };

            Some(Path {
                segments: vec![segment],
            })
        }
        ExprKind::Field(inner, field) => {
            let mut path = expr_to_path(inner)?;
            path.segments.push(field.clone());
            Some(path)
        }
        _ => None,
    }
}
