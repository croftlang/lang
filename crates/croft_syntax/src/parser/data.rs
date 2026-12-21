//! Structs, enums and constants.

use super::{ParseResult, Parser};
use crate::ast::{ConstDecl, EnumDecl, Field, Identifier, Invariant, RecordDecl, ValueDecl};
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
}
