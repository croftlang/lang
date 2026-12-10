//! Values, entities, enums, constants and identities.

use super::{ParseResult, Parser};
use crate::ast::{ConstDecl, EnumDecl, Field, Identifier, IdentityDecl, RecordDecl, ValueDecl};
use crate::keyword::Keyword;
use crate::span::Diagnostic;
use crate::token::TokenKind;

impl Parser {
    /// A value or an entity: fields and invariants in braces.
    pub(super) fn parse_value(&mut self, keyword: Keyword) -> ParseResult<ValueDecl> {
        let doc = self.doc();

        self.expect_keyword(keyword)?;

        let name = self.expect_identifier()?;

        let type_parameters = if keyword == Keyword::Value {
            self.parse_type_parameters()?
        } else {
            Vec::new()
        };

        if keyword == Keyword::Value && self.check(&TokenKind::Colon) {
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

    /// `value Score: Int where Range(0, 999_999)`: one field, `value`, with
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
            is_identity: false,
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

    /// `enum Item { include Room.Error, Coins(count: Int), Flask }`: variants,
    /// each with optional fields, and any `include` lines.
    pub(super) fn parse_enum(&mut self) -> ParseResult<EnumDecl> {
        let doc = self.doc();

        self.expect_keyword(Keyword::Enum)?;

        let name = self.expect_identifier()?;

        self.expect(&TokenKind::LeftBrace)?;

        let (mut includes, mut variants) = (Vec::new(), Vec::new());

        while !self.eat(&TokenKind::RightBrace) {
            if self.check_word("include") {
                self.advance();
                includes.push(self.parse_path()?);
                self.end_item(&TokenKind::RightBrace, "variants")?;
                continue;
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

    /// `const MAX_ENEMIES: Int where Range(1, 99) = 16`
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
        })
    }

    /// `identity RoomId for Room: Int where Range(1, 20)`
    pub(super) fn parse_identity(&mut self) -> ParseResult<IdentityDecl> {
        let doc = self.doc();

        self.expect_keyword(Keyword::Identity)?;

        let name = self.expect_identifier()?;

        if !self.check_word("for") {
            let message = format!(
                "an identity names the aggregate or entity it identifies: \
                 `identity {} for Name: Int`",
                name.name
            );

            return Err(Diagnostic::new(message, self.span()));
        }

        self.advance();

        let owner = self.parse_path()?;

        self.expect(&TokenKind::Colon)?;

        let ty = self.parse_type()?;
        let constraints = self.parse_constraints()?;

        Ok(IdentityDecl {
            doc,
            name,
            owner,
            ty,
            constraints,
        })
    }
}
