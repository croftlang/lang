//! Files and modules.
//!
//! A file may start with a header line, `module fares`, after its comments.
//! Every file with the same header is part of one module. A file without
//! one is part of the program's root module, which analysis names after the
//! package. Each declaration may have decorators on the lines above it,
//! such as `@export`.

use super::behaviour::Owner;
use super::types::ImportedList;
use super::{ParseResult, Parser};
use crate::ast::{ContextDecl, ContextItem, Decorator, File, Identifier, ImportDecl, Path};
use crate::keyword::Keyword;
use crate::span::Diagnostic;
use crate::token::TokenKind;

/// What an old `export { ... }` list gets: the decorator replaced it.
pub(super) const EXPORT_LIST_REMOVED: &str =
    "`export { ... }` was removed from Croft: write `@export` on the line above each declaration it listed";

impl Parser {
    /// The file's module: its header line, if it has one, and every
    /// declaration after it.
    pub(super) fn parse_file(&mut self) -> ParseResult<File> {
        let doc = self.doc();
        let name = self.parse_module_header()?;

        let mut items = Vec::new();

        while !self.check(&TokenKind::EndOfFile) {
            items.extend(self.parse_module_item(&name.name)?);
            self.end_item(&TokenKind::EndOfFile, "declarations")?;
        }

        let mut file = File::default();
        file.contexts.push(ContextDecl { doc, name, items });

        Ok(file)
    }

    /// `module fares`, the file's header line. A file without one gets an
    /// empty name, for the root module, which analysis names.
    fn parse_module_header(&mut self) -> ParseResult<Identifier> {
        let next = &self.peek_nth(1);
        let named = matches!(next.kind, TokenKind::Identifier(_) | TokenKind::Keyword(_));
        let is_header = self.check_word("module") && named && !next.newline_before;

        if let (true, TokenKind::Keyword(keyword)) = (is_header, &next.kind) {
            let message = format!(
                "`{}` is a keyword, so it can't name a module",
                keyword.as_str()
            );

            return Err(Diagnostic::new(message, next.span));
        }

        if !is_header {
            return Ok(Identifier {
                name: String::new(),
                span: self.span(),
            });
        }

        self.advance();

        let name = self.expect_identifier()?;

        if self.check(&TokenKind::Dot) && !self.peek().newline_before {
            let message = "a module's name is one word in snake_case, such as `module fares`";
            return Err(Diagnostic::new(message, self.span()));
        }

        if !is_module_name(&name.name) {
            let message = format!(
                "module names are written in snake_case: `module {}`",
                snake_case(&name.name)
            );

            return Err(Diagnostic::new(message, name.span));
        }

        if !self.peek().newline_before && !self.check(&TokenKind::EndOfFile) {
            return Err(self.unexpected("a new line after the module's name"));
        }

        Ok(name)
    }

    /// One declaration in the module `module`, with its decorators. An
    /// `@export` on it adds its name to the module's exports.
    fn parse_module_item(&mut self, module: &str) -> ParseResult<Vec<ContextItem>> {
        let decorators = self.parse_decorators()?;

        self.reject_old_term_list()?;
        self.reject_private(Owner::Context(module))?;

        if let Some(removed) = self.removed_declaration() {
            return Err(removed);
        }

        if self.check_word("export") && self.peek_nth(1).kind == TokenKind::LeftBrace {
            return Err(Diagnostic::new(EXPORT_LIST_REMOVED, self.span()));
        }

        // `channel` is only special here, so a program can still name a
        // value `channel`.
        let item = if self.check_word("channel")
            && matches!(self.peek_nth(1).kind, TokenKind::Identifier(_))
        {
            ContextItem::Channel(self.parse_channel()?)
        } else {
            self.parse_keyword_item(module)?
        };

        let mut items = vec![item];

        if let Some(export) = decorators.iter().find(|d| d.name.name == "export") {
            let Some(name) = declared_name(&items[0]) else {
                let message = "`@export` goes on a declaration, and an import can't be exported";
                return Err(Diagnostic::new(message, export.name.span));
            };

            let exported = Identifier {
                name: name.name.clone(),
                span: export.name.span,
            };

            items.push(ContextItem::Export(vec![Path {
                segments: vec![exported],
            }]));
        }

        Ok(items)
    }

    /// A declaration that starts with its keyword.
    fn parse_keyword_item(&mut self, module: &str) -> ParseResult<ContextItem> {
        let TokenKind::Keyword(keyword) = self.peek().kind else {
            return Err(self
                .misplaced_in_file()
                .unwrap_or_else(|| self.unexpected("a declaration")));
        };

        let item = match keyword {
            Keyword::Import => ContextItem::Import(self.parse_import()?),
            Keyword::Value => ContextItem::Value(self.parse_value()?),
            Keyword::Enum => ContextItem::Enum(self.parse_enum()?),
            Keyword::Error => ContextItem::Error(self.parse_error()?),
            Keyword::Const => ContextItem::Const(self.parse_const()?),
            Keyword::Constraint => ContextItem::Constraint(self.parse_constraint()?),
            Keyword::Signature => ContextItem::Signature(self.parse_signature_declaration()?),
            Keyword::Fn => ContextItem::Function(self.parse_function(Owner::Context(module))?),
            Keyword::Service => ContextItem::Service(self.parse_service()?),
            Keyword::Port => ContextItem::Port(self.parse_port()?),
            Keyword::Adapter => ContextItem::Adapter(self.parse_adapter()?),
            _ => {
                return Err(self
                    .misplaced_in_file()
                    .unwrap_or_else(|| self.unexpected("a declaration")));
            }
        };

        Ok(item)
    }

    /// The decorators before a declaration, `@export` or `@name(arguments)`,
    /// on the lines above it or in front of it on its own line. Each may be
    /// written once. A comment above the first is the declaration's doc.
    pub(super) fn parse_decorators(&mut self) -> ParseResult<Vec<Decorator>> {
        let mut decorators: Vec<Decorator> = Vec::new();
        let doc = self.doc();

        while self.check(&TokenKind::At) {
            self.advance();

            let name = self.expect_identifier()?;

            let arguments = if self.check(&TokenKind::LeftParen) && !self.peek().newline_before {
                (self.parse_arguments()?.into_iter())
                    .map(|argument| argument.value)
                    .collect()
            } else {
                Vec::new()
            };

            if name.name != "export" {
                let message = format!(
                    "there's no decorator `@{}`: the only one is `@export`",
                    name.name
                );

                return Err(Diagnostic::new(message, name.span));
            }

            if !arguments.is_empty() {
                let message = "`@export` takes no arguments";
                return Err(Diagnostic::new(message, name.span));
            }

            if decorators.iter().any(|d| d.name.name == name.name) {
                let message = format!("`@{}` is written twice here", name.name);
                return Err(Diagnostic::new(message, name.span));
            }

            decorators.push(Decorator { name, arguments });
        }

        if !decorators.is_empty() && self.doc().is_empty() {
            self.give_doc(doc);
        }

        Ok(decorators)
    }

    /// `import { EnemyId, Room.EnemyDefeated } from Dungeon`
    pub(super) fn parse_import(&mut self) -> ParseResult<ImportDecl> {
        self.expect_keyword(Keyword::Import)?;

        let names = self.parse_imported_names(ImportedList::Import)?;

        self.expect_word("from")?;

        let from = self.parse_path()?;
        Ok(ImportDecl { names, from })
    }

    /// Term lists were once written `publish { ... }` and `use { ... } from`,
    /// so the old words get an error that says what replaced them.
    pub(super) fn reject_old_term_list(&self) -> ParseResult<()> {
        if self.peek_nth(1).kind != TokenKind::LeftBrace {
            return Ok(());
        }

        if self.check_word("publish") {
            return Err(Diagnostic::new(EXPORT_LIST_REMOVED, self.span()));
        }

        if !self.check_word("use") {
            return Ok(());
        }

        let (names, mut offset) = self.written_names(2);
        let mut rewritten = format!("import {{ {names} }}");

        if offset > 2 && self.peek_nth(offset).kind == TokenKind::RightBrace {
            offset += 1;

            if is_word(&self.peek_nth(offset).kind, "from") {
                let (from, _) = self.written_names(offset + 1);
                rewritten = format!("{rewritten} from {from}");
            }
        }

        let message = format!("`use` is now `import`: `{rewritten}`");

        Err(Diagnostic::new(message, self.span()))
    }

    /// The names, dots, commas and `as` written from token `offset` on, as
    /// text, and the offset of the first token after them.
    fn written_names(&self, mut offset: usize) -> (String, usize) {
        let mut text = String::new();
        let mut after_name = false;

        loop {
            match &self.peek_nth(offset).kind {
                TokenKind::Identifier(name) => {
                    if after_name {
                        text.push(' ');
                    }

                    text.push_str(name);
                    after_name = true;
                }
                TokenKind::Dot => {
                    text.push('.');
                    after_name = false;
                }
                TokenKind::Comma => {
                    text.push_str(", ");
                    after_name = false;
                }
                _ => return (text, offset),
            }

            offset += 1;
        }
    }
}

/// The name a declaration is known by, for `@export`. An import has none.
fn declared_name(item: &ContextItem) -> Option<&Identifier> {
    let name = match item {
        ContextItem::Export(_) | ContextItem::Import(_) => return None,
        ContextItem::Value(value) => &value.name,
        ContextItem::Enum(enum_decl) => &enum_decl.name,
        ContextItem::Error(error) => &error.name,
        ContextItem::Const(constant) => &constant.name,
        ContextItem::Constraint(constraint) => &constraint.name,
        ContextItem::Signature(signature) => &signature.name,
        ContextItem::Function(function) => &function.name,
        ContextItem::Service(service) => &service.name,
        ContextItem::Port(port) => &port.name,
        ContextItem::Adapter(adapter) => &adapter.name,
        ContextItem::Channel(channel) => &channel.name,
    };

    Some(name)
}

/// Whether `name` can name a module: lowercase letters, digits and
/// underscores, starting with a letter.
pub fn is_module_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_lowercase())
        && (name.chars()).all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// `name` in snake_case, for a message: `ferry_routes` for `FerryRoutes`.
fn snake_case(name: &str) -> String {
    let mut snake = String::new();

    for (index, c) in name.chars().enumerate() {
        if c.is_ascii_uppercase() && index > 0 && !snake.ends_with('_') {
            snake.push('_');
        }

        snake.push(c.to_ascii_lowercase());
    }

    snake.replace('-', "_")
}

/// Whether `kind` is the identifier `word`.
fn is_word(kind: &TokenKind, word: &str) -> bool {
    matches!(kind, TokenKind::Identifier(name) if name == word)
}
