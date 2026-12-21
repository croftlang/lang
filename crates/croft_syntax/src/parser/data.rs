//! Structs, enums, errors and constants.

use super::{ParseResult, Parser};
use crate::ast::{
    ConstDecl, ContextItem, EnumDecl, Field, Identifier, Invariant, Path, RecordDecl, ValueDecl,
};
use crate::keyword::Keyword;
use crate::span::Diagnostic;
use crate::token::TokenKind;

impl Parser {
    /// A struct: fields and invariants in braces, or one value's type after
    /// a `:`.
    pub(super) fn parse_value(&mut self) -> ParseResult<ValueDecl> {
        let doc = self.doc();

        self.expect_keyword(Keyword::Struct)?;

        let name = self.expect_identifier()?;
        let type_parameters = self.parse_type_parameters()?;

        if self.check(&TokenKind::Colon) {
            return self.parse_single_value(doc, name);
        }

        self.expect(&TokenKind::LeftBrace)?;

        let (mut fields, mut invariants) = (Vec::new(), Vec::new());

        while !self.eat(&TokenKind::RightBrace) {
            if self.check_keyword(Keyword::Invariant) {
                invariants.push(self.parse_invariant()?);
            } else {
                fields.push(self.parse_field()?);
            }

            self.end_item(&TokenKind::RightBrace, "fields")?;
        }

        Ok(ValueDecl {
            doc,
            name,
            type_parameters,
            fields,
            invariants,
            single: false,
        })
    }

    /// `struct Score: Int & Range(0, 999_999)`: one field, `value`, with
    /// the type and constraints written after the name.
    fn parse_single_value(&mut self, doc: Vec<String>, name: Identifier) -> ParseResult<ValueDecl> {
        self.expect(&TokenKind::Colon)?;

        let ty = self.parse_type()?;
        let constraints = self.parse_constraints()?;

        let field = Field {
            doc: Vec::new(),
            name: Identifier {
                name: "value".to_string(),
                span: name.span,
            },
            ty,
            constraints,
            value: None,
        };

        Ok(ValueDecl {
            doc,
            name,
            type_parameters: Vec::new(),
            fields: vec![field],
            invariants: Vec::new(),
            single: true,
        })
    }

    /// `enum Item { ..Locked, Coins(count: Int), Flask }`: variants, each
    /// with optional fields, and what each `..` takes in.
    pub(super) fn parse_enum(&mut self) -> ParseResult<EnumDecl> {
        let doc = self.doc();

        self.expect_keyword(Keyword::Enum)?;

        let name = self.expect_identifier()?;

        self.expect(&TokenKind::LeftBrace)?;

        let (mut includes, mut variants) = (Vec::new(), Vec::new());

        while !self.eat(&TokenKind::RightBrace) {
            if self.eat(&TokenKind::DotDot) {
                includes.push(self.parse_path()?);
                self.end_item(&TokenKind::RightBrace, "variants")?;
                continue;
            }

            if self.check_word("include") && self.peek_nth(1).kind != TokenKind::LeftParen {
                let named = match self.peek_nth(1).kind.clone() {
                    TokenKind::Identifier(name) => name,
                    _ => "Error".to_string(),
                };

                let message = format!(
                    "`include` was removed from Croft: write `..{named}` among the variants"
                );

                return Err(Diagnostic::new(message, self.span()));
            }

            let doc = self.doc();
            let name = self.expect_identifier()?;

            let fields = if self.check(&TokenKind::LeftParen) {
                self.parse_variant_fields()?
            } else {
                Vec::new()
            };

            variants.push(RecordDecl { doc, name, fields });
            self.end_item(&TokenKind::RightBrace, "variants")?;
        }

        Ok(EnumDecl {
            doc,
            name,
            error: false,
            includes,
            variants,
        })
    }

    /// `const MAX_ENEMIES: Int & Range(1, 99) = 16`
    pub(super) fn parse_const(&mut self) -> ParseResult<ConstDecl> {
        let doc = self.doc();

        self.expect_keyword(Keyword::Const)?;

        let name = self.expect_identifier()?;

        self.expect(&TokenKind::Colon)?;

        let ty = self.parse_type()?;
        let constraints = self.parse_constraints()?;

        self.expect(&TokenKind::Equal)?;

        let value = self.parse_expression()?;

        Ok(ConstDecl {
            doc,
            name,
            ty,
            constraints,
            value,
            mutable: false,
        })
    }

    /// `invariant ExitClear or ExitBlocked`
    pub(super) fn parse_invariant(&mut self) -> ParseResult<Invariant> {
        self.expect_keyword(Keyword::Invariant)?;

        let constraint = self.parse_constraint_use()?;

        let error = if self.eat_keyword(Keyword::Or) {
            Some(self.parse_or_operand()?)
        } else {
            None
        };

        Ok(Invariant { constraint, error })
    }

    /// An error: `error Closed`, `error Overbooked { requested: Int }` with
    /// fields, or `error FerryError { Cancelled, NoSailing(route: Route),
    /// ..Overbooked }` with variants and the errors each `..` takes in. An
    /// error has fields or variants, never both.
    pub(super) fn parse_error(&mut self) -> ParseResult<ContextItem> {
        let doc = self.doc();

        self.advance();

        let name = self.expect_identifier()?;

        if !self.check(&TokenKind::LeftBrace) || self.peek().newline_before {
            let fields = Vec::new();
            return Ok(ContextItem::Error(RecordDecl { doc, name, fields }));
        }

        self.advance();

        let mut fields: Vec<Field> = Vec::new();
        let mut variants: Vec<RecordDecl> = Vec::new();
        let mut includes: Vec<Path> = Vec::new();

        while !self.eat(&TokenKind::RightBrace) {
            let start = self.span();

            if self.eat(&TokenKind::DotDot) {
                includes.push(self.parse_path()?);
            } else if self.is_variant_name() {
                let doc = self.doc();
                let name = self.expect_identifier()?;

                let fields = if self.check(&TokenKind::LeftParen) {
                    self.parse_variant_fields()?
                } else {
                    Vec::new()
                };

                variants.push(RecordDecl { doc, name, fields });
            } else {
                fields.push(self.parse_field()?);
            }

            let has_variants = !variants.is_empty() || !includes.is_empty();

            if has_variants && !fields.is_empty() {
                return Err(Diagnostic::new(mixed_error(&name.name), start));
            }

            self.end_item(&TokenKind::RightBrace, "variants")?;
        }

        if variants.is_empty() && includes.is_empty() {
            return Ok(ContextItem::Error(RecordDecl { doc, name, fields }));
        }

        Ok(ContextItem::Enum(EnumDecl {
            doc,
            name,
            error: true,
            includes,
            variants,
        }))
    }

    /// Whether the next item in an error's braces is a variant: a name
    /// starting with a capital that isn't followed by a `:`.
    fn is_variant_name(&self) -> bool {
        let TokenKind::Identifier(name) = &self.peek().kind else {
            return false;
        };

        let capital = name.starts_with(|c: char| c.is_ascii_uppercase());

        capital && self.peek_nth(1).kind != TokenKind::Colon
    }
}

/// The error for an error declared with both fields and variants.
fn mixed_error(name: &str) -> String {
    format!(
        "`{name}` has both fields and variants, and an error has one or the other: write \
         `error {name} {{ reason: String }}` for fields, or `error {name} {{ Closed, ..Overbooked }}` \
         for variants"
    )
}
