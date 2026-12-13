//! Paths, imported names, types, fields and parameters.

use super::{ParseResult, Parser};
use crate::ast::{ConstraintUse, Field, Identifier, ImportedName, Parameter, Path, TypeExpr};
use crate::keyword::Keyword;
use crate::span::Diagnostic;
use crate::token::TokenKind;

/// Which list of names is being read, for what its errors say.
#[derive(Clone, Copy)]
pub(super) enum ImportedList {
    /// `calls { Screen, Keyboard as keys } from Dungeon`
    Calls,
    /// `import { EnemyId, Room.EnemyDefeated } from Dungeon`
    Import,
}

impl Parser {
    /// A name, possibly dotted: `Room.EnemyDefeated`.
    pub(super) fn parse_path(&mut self) -> ParseResult<Path> {
        let mut segments = vec![self.expect_identifier()?];

        while self.eat(&TokenKind::Dot) {
            segments.push(self.expect_identifier()?);
        }

        Ok(Path { segments })
    }

    /// `{ RoomId, Room.EnemyDefeated }`, with optional commas.
    pub(super) fn parse_path_list(&mut self) -> ParseResult<Vec<Path>> {
        self.expect(&TokenKind::LeftBrace)?;

        let mut paths = Vec::new();

        while !self.eat(&TokenKind::RightBrace) {
            paths.push(self.parse_path()?);
            self.end_item(&TokenKind::RightBrace, "names")?;
        }

        Ok(paths)
    }

    /// `{ RoomId, Room.EnemyDefeated as Defeated }`, with optional commas: the
    /// names a `import` or `calls` brings in, each with an optional alias after `as`.
    pub(super) fn parse_imported_names(
        &mut self,
        list: ImportedList,
    ) -> ParseResult<Vec<ImportedName>> {
        self.expect(&TokenKind::LeftBrace)?;

        let mut names: Vec<ImportedName> = Vec::new();

        while !self.eat(&TokenKind::RightBrace) {
            if let (true, Some(last)) = (self.check_word("from"), names.last()) {
                return Err(self.misplaced_from(list, &last.path.text()));
            }

            let path = self.parse_path()?;
            let mut alias = None;

            if self.check_word("as") {
                self.advance();
                alias = Some(self.expect_identifier()?);
            }

            if self.check_word("from") && !self.peek().newline_before {
                return Err(self.misplaced_from(list, &path.text()));
            }

            names.push(ImportedName { path, alias });
            self.end_item(&TokenKind::RightBrace, "names")?;
        }

        Ok(names)
    }

    /// The error for `from` written inside the braces after `name`, as in
    /// `calls { Console, Files from Std.Files }`: a `from` comes after the
    /// `}` and applies to every name in the list.
    fn misplaced_from(&mut self, list: ImportedList, name: &str) -> Diagnostic {
        let span = self.span();
        self.advance();

        let context = match self.parse_path() {
            Ok(path) => path.text(),
            Err(_) => "Context".to_string(),
        };

        let (word, what, article) = match list {
            ImportedList::Calls => ("calls", "port", "a"),
            ImportedList::Import => ("import", "name", "an"),
        };

        let message = format!(
            "`from` goes after the `}}` and applies to every {what} in the list: put `{name}` in {article} `{word}` of its own, `{word} {{ {name} }} from {context}`"
        );

        Diagnostic::new(message, span)
    }

    /// A type: `Int`, `List<Room.Enemy>`, or `Decimal<2>` with a number.
    pub(super) fn parse_type(&mut self) -> ParseResult<TypeExpr> {
        self.nested(Self::parse_type_inside)
    }

    /// A type, read one level deeper than the type around it.
    fn parse_type_inside(&mut self) -> ParseResult<TypeExpr> {
        let path = self.parse_path()?;
        let mut arguments = Vec::new();
        let mut number = None;

        if self.eat(&TokenKind::Less) {
            if let TokenKind::Int(value) = self.peek().kind {
                self.advance();
                number = Some(value);
                self.close_type_arguments()?;

                return Ok(TypeExpr {
                    path,
                    arguments,
                    number,
                    constraint: None,
                });
            }

            loop {
                let mut argument = self.parse_type()?;
                argument.constraint = self.parse_argument_constraint()?.map(Box::new);
                arguments.push(argument);

                if !self.eat(&TokenKind::Comma) {
                    break;
                }
            }

            self.close_type_arguments()?;
        }

        Ok(TypeExpr {
            path,
            arguments,
            number,
            constraint: None,
        })
    }

    /// The one constraint a type argument may have, after `where` inside the
    /// angle brackets: `Length(0, 8)` in `List<String where Length(0, 8)>`.
    /// A comma there starts the next type argument, so only one fits, and
    /// `each` and `or` belong after the whole type rather than here.
    fn parse_argument_constraint(&mut self) -> ParseResult<Option<ConstraintUse>> {
        if !self.eat_keyword(Keyword::Where) {
            return Ok(None);
        }

        if self.check_keyword(Keyword::Each) {
            return Err(Diagnostic::new(
                "`each` can't go inside angle brackets: write it after the whole type, as in `List<String> where each Alive`",
                self.span(),
            ));
        }

        let constraint = self.parse_constraint_use()?;

        if self.check_keyword(Keyword::Or) {
            return Err(Diagnostic::new(
                "a type argument's constraint can't name an error with `or`: put the constraint after the whole type instead",
                self.span(),
            ));
        }

        Ok(Some(constraint))
    }

    /// A field: `hit_points: Int where Range(0, 100)`, with a starting value
    /// after `=` in an adapter.
    pub(super) fn parse_field(&mut self) -> ParseResult<Field> {
        let doc = self.doc();

        if let Some(misplaced) = self.identity_in_fields(None) {
            return Err(misplaced);
        }

        let name = self.expect_identifier()?;

        self.expect(&TokenKind::Colon)?;

        let ty = self.parse_type()?;
        let constraints = self.parse_constraints()?;

        let value = if self.eat(&TokenKind::Equal) {
            Some(self.parse_expression()?)
        } else {
            None
        };

        Ok(Field {
            value,
            doc,
            name,
            ty,
            constraints,
            is_identity: false,
        })
    }

    /// Fields in braces, separated by commas or new lines.
    pub(super) fn parse_field_block(&mut self) -> ParseResult<Vec<Field>> {
        self.expect(&TokenKind::LeftBrace)?;

        let mut fields = Vec::new();

        while !self.eat(&TokenKind::RightBrace) {
            fields.push(self.parse_field()?);
            self.end_item(&TokenKind::RightBrace, "fields")?;
        }

        Ok(fields)
    }

    /// An enum variant's fields: `Coins(count: Int where Range(1, 99))`.
    pub(super) fn parse_variant_fields(&mut self) -> ParseResult<Vec<Field>> {
        self.expect(&TokenKind::LeftParen)?;

        let mut fields = Vec::new();

        while !self.eat(&TokenKind::RightParen) {
            fields.push(self.parse_field()?);
            self.end_item(&TokenKind::RightParen, "fields")?;
        }

        Ok(fields)
    }

    /// `(enemy_id: EnemyId, damage: Int where Range(1, 20))`
    pub(super) fn parse_parameters(&mut self) -> ParseResult<Vec<Parameter>> {
        self.expect(&TokenKind::LeftParen)?;

        let mut parameters = Vec::new();

        while !self.eat(&TokenKind::RightParen) {
            let name = self.expect_identifier()?;
            let mut types = Vec::new();

            if self.eat(&TokenKind::Colon) {
                types.push(self.parse_type()?);

                while self.eat_keyword(Keyword::Or) {
                    types.push(self.parse_type()?);
                }
            }

            let constraints = self.parse_constraints()?;

            parameters.push(Parameter {
                name,
                types,
                constraints,
                named_in_contract: Vec::new(),
            });

            if !self.eat(&TokenKind::Comma) {
                self.expect(&TokenKind::RightParen)?;
                break;
            }
        }

        Ok(parameters)
    }

    /// The `>` that ends type arguments. In `List<List<Int>>` the lexer reads
    /// `>>` as one token, so it is split, leaving the second `>` for the outer type.
    fn close_type_arguments(&mut self) -> ParseResult<()> {
        if self.check(&TokenKind::ShiftRight) {
            self.split_shift_right();
            return Ok(());
        }

        self.expect(&TokenKind::Greater)?;

        Ok(())
    }

    /// `<A, B>` after a generic value's or function's name, or nothing.
    pub(super) fn parse_type_parameters(&mut self) -> ParseResult<Vec<Identifier>> {
        let mut parameters = Vec::new();

        if !self.eat(&TokenKind::Less) {
            return Ok(parameters);
        }

        loop {
            parameters.push(self.expect_identifier()?);

            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }

        self.close_type_arguments()?;

        Ok(parameters)
    }
}
