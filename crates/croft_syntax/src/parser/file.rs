//! Files and modules.
//!
//! A file may start with a header line, `module fares`, after its comments.
//! Every file with the same header is part of one module. A file without
//! one is part of the program's root module, which analysis names after the
//! package. Each declaration may have decorators on the lines above it,
//! such as `@export`.

use super::behaviour::Owner;
use super::channel::snake_case;
use super::{ParseResult, Parser};
use crate::ast::{
    ContextDecl, ContextItem, Decorator, Expr, ExprKind, File, Identifier, ImportDecl,
    NamedArgument, Path,
};
use crate::keyword::Keyword;
use crate::span::Diagnostic;
use crate::token::TokenKind;

/// Every decorator Croft knows.
const DECORATORS: [&str; 7] = [
    "export",
    "extern",
    "port",
    "adapter",
    "task",
    "io",
    "constraint",
];

/// The decorators that say what a function is. A function has at most one.
const FUNCTION_KINDS: [&str; 3] = ["port", "adapter", "task"];

/// The decorators a named signature may have above it.
const SIGNATURE_DECORATORS: [&str; 2] = ["export", "io"];

/// What an old `export { ... }` list gets: the decorator replaced it.
pub(super) const EXPORT_LIST_REMOVED: &str =
    "`export { ... }` was removed from Croft: write `@export` on the line above each declaration it listed";

/// The error for `@export` on a module's `let mut`.
pub(super) const EXPORTED_LET_MUT: &str = "a module's `let mut` can't be exported: other modules \
                                           change it by calling an `@io` function in its module";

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

        let named = matches!(self.peek_nth(1).kind, TokenKind::Identifier(_));

        if let Some(removed) = self.removed_declaration() {
            return Err(removed);
        }

        if self.check_word("export") && self.peek_nth(1).kind == TokenKind::LeftBrace {
            return Err(Diagnostic::new(EXPORT_LIST_REMOVED, self.span()));
        }

        // `channel`, `error` and `signature` are only special here, so a
        // program can still name a value `channel`, `error` or `signature`.
        // `constraint` is only read here to say what replaced it.
        if self.check_word("constraint") && named {
            return Err(self.old_constraint());
        }

        let item = if self.check_word("channel") && named {
            ContextItem::Channel(self.parse_channel()?)
        } else if self.check_word("error") && named {
            self.parse_error()?
        } else if self.check_word("signature") && named {
            self.parse_signature_item(module, &decorators)?
        } else {
            self.parse_keyword_item(module, &decorators)?
        };

        if !matches!(item, ContextItem::Function(_) | ContextItem::Signature(_)) {
            let allowed = |d: &&Decorator| {
                d.name.name == "export"
                    || (d.name.name == "constraint" && matches!(item, ContextItem::Constraint(_)))
            };

            if let Some(decorator) = decorators.iter().find(|d| !allowed(d)) {
                let message = format!("`@{}` goes on a `fn`", decorator.name.name);
                return Err(Diagnostic::new(message, decorator.name.span));
            }
        }

        let mut items = vec![item];

        if let Some(export) = decorators.iter().find(|d| d.name.name == "export") {
            let Some(name) = declared_name(&items[0]) else {
                let message = "`@export` goes on a declaration, and an import can't be exported";
                return Err(Diagnostic::new(message, export.name.span));
            };

            if matches!(&items[0], ContextItem::Const(constant) if constant.mutable) {
                return Err(Diagnostic::new(EXPORTED_LET_MUT, export.name.span));
            }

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
    fn parse_keyword_item(
        &mut self,
        module: &str,
        decorators: &[Decorator],
    ) -> ParseResult<ContextItem> {
        let TokenKind::Keyword(keyword) = self.peek().kind else {
            return Err(self
                .misplaced_in_file()
                .unwrap_or_else(|| self.unexpected("a declaration")));
        };

        let item = match keyword {
            Keyword::Import => ContextItem::Import(self.parse_import()?),
            Keyword::Struct => ContextItem::Value(self.parse_value()?),
            Keyword::Enum => ContextItem::Enum(self.parse_enum()?),
            Keyword::Const => ContextItem::Const(self.parse_const()?),
            Keyword::Let => ContextItem::Const(self.parse_module_let()?),
            Keyword::Fn if decorators.iter().any(|d| d.name.name == "constraint") => {
                ContextItem::Constraint(self.parse_constraint_function(module, decorators)?)
            }
            Keyword::Fn => self.parse_decorated_function(module, decorators)?,
            _ => {
                return Err(self
                    .misplaced_in_file()
                    .unwrap_or_else(|| self.unexpected("a declaration")));
            }
        };

        Ok(item)
    }

    /// `signature Handler(request: Request): Response`, with the decorators
    /// above it, which may only be `@io` and `@export`.
    fn parse_signature_item(
        &mut self,
        module: &str,
        decorators: &[Decorator],
    ) -> ParseResult<ContextItem> {
        let name = match &self.peek_nth(1).kind {
            TokenKind::Identifier(name) => name.clone(),
            _ => String::new(),
        };

        let misplaced =
            (decorators.iter()).find(|d| !SIGNATURE_DECORATORS.contains(&d.name.name.as_str()));

        if let Some(decorator) = misplaced {
            let message = if decorator.name.name == "extern" {
                format!(
                    "`@extern` can't go on a named signature: C outside the program can only \
                     call a plain function with a body, such as `fn {name}(...) {{ ... }}`"
                )
            } else {
                format!(
                    "`@{}` can't go on named signature `{name}`: only `@io` and `@export` \
                     go above a `signature`",
                    decorator.name.name
                )
            };

            return Err(Diagnostic::new(message, decorator.name.span));
        }

        let mut signature = self.parse_named_signature(Owner::Context(module))?;
        signature.decorators = decorators.to_vec();

        Ok(ContextItem::Signature(signature))
    }

    /// The decorators before a declaration, `@export` or `@name(arguments)`,
    /// on their own lines above it. Several may share a line, separated by
    /// commas: `@export, @io`. Each may be written once. A comment above
    /// the first is the declaration's doc.
    pub(super) fn parse_decorators(&mut self) -> ParseResult<Vec<Decorator>> {
        let mut decorators: Vec<Decorator> = Vec::new();
        let doc = self.doc();

        while self.check(&TokenKind::At) {
            self.advance();

            let name = self.expect_identifier()?;

            let (arguments, named) =
                if self.check(&TokenKind::LeftParen) && !self.peek().newline_before {
                    self.parse_decorator_arguments()?
                } else {
                    (Vec::new(), Vec::new())
                };

            if name.name == "signature" {
                return Err(self.old_signature(name.span));
            }

            if !DECORATORS.contains(&name.name.as_str()) {
                let message = format!(
                    "there's no decorator `@{}`: they're `@export`, `@extern`, `@port`, \
                     `@adapter(...)`, `@task`, `@io` and `@constraint`",
                    name.name
                );

                return Err(Diagnostic::new(message, name.span));
            }

            if name.name == "adapter" {
                if let ([], [first, ..]) = (&arguments[..], &named[..]) {
                    let message = port_first(None, &named);
                    return Err(Diagnostic::new(message, first.name.span));
                }

                let port = (arguments.len() == 1)
                    .then(|| arguments[0].as_path())
                    .flatten();

                if port.is_none_or(|port| port.segments.len() < 2) {
                    let message = "`@adapter` names the port function it fills, with its \
                                   module in front: `@adapter(console.print)`";
                    return Err(Diagnostic::new(message, name.span));
                }

                if let Some(error) = adapter_c_error(&arguments[0], &named) {
                    return Err(error);
                }
            } else if let Some(first) = named.first() {
                let message = match ADAPTER_ARGUMENTS.contains(&first.name.name.as_str()) {
                    true => format!(
                        "`@{}` takes no arguments: only `@adapter` takes `native:`, `assembly:` and `libraries:`",
                        name.name
                    ),
                    false => format!("`@{}` takes no arguments", name.name),
                };

                return Err(Diagnostic::new(message, first.name.span));
            } else if !arguments.is_empty() {
                let message = format!("`@{}` takes no arguments", name.name);
                return Err(Diagnostic::new(message, name.span));
            }

            if decorators.iter().any(|d| d.name.name == name.name) {
                let message = format!("`@{}` is written twice here", name.name);
                return Err(Diagnostic::new(message, name.span));
            }

            let decorator = Decorator {
                name,
                arguments,
                named,
            };
            self.end_decorator(&decorator)?;
            decorators.push(decorator);
        }

        if let Some(error) = self.decorators_on_declaration_line(&decorators) {
            return Err(error);
        }

        if !decorators.is_empty() && self.doc().is_empty() {
            self.give_doc(doc);
        }

        Ok(decorators)
    }

    /// A decorator's arguments in brackets: the positional ones, then the
    /// named ones, `native: ["desktop.c"]`. Any named argument before a
    /// positional one is kept in place, for `@adapter` to report. A name
    /// followed by `=` is told named arguments take `:`.
    fn parse_decorator_arguments(&mut self) -> ParseResult<(Vec<Expr>, Vec<NamedArgument>)> {
        self.expect(&TokenKind::LeftParen)?;

        let mut arguments = Vec::new();
        let mut named: Vec<NamedArgument> = Vec::new();

        while !self.eat(&TokenKind::RightParen) {
            let written = self.argument_name();

            if let Some(name) = written
                .clone()
                .filter(|_| self.peek_nth(1).kind == TokenKind::Equal)
            {
                self.advance();
                self.advance();

                let value = self.with_records(true, Self::parse_expression)?;
                let message = format!(
                    "a named argument takes `:`, as in `{}: {}`",
                    name.name,
                    value.text()
                );

                return Err(Diagnostic::new(message, name.span));
            }

            if let Some(name) = written.filter(|_| self.peek_nth(1).kind == TokenKind::Colon) {
                self.advance();
                self.advance();

                let value = self.with_records(true, Self::parse_expression)?;
                named.push(NamedArgument { name, value });
            } else {
                let value = self.with_records(true, Self::parse_expression)?;

                // A positional argument after a named one keeps its place
                // after it, so `@adapter` can say the port goes first.
                match named.is_empty() {
                    true => arguments.push(value),
                    false => {
                        return Err(Diagnostic::new(
                            port_first(Some(&value), &named),
                            named[0].name.span,
                        ))
                    }
                }
            }

            if !self.eat(&TokenKind::Comma) {
                self.expect(&TokenKind::RightParen)?;
                break;
            }
        }

        Ok((arguments, named))
    }

    /// The next token as the name of a named argument: a name, or the word
    /// `native`, which `@adapter` takes as one.
    fn argument_name(&self) -> Option<Identifier> {
        let name = match &self.peek().kind {
            TokenKind::Identifier(name) => name.clone(),
            TokenKind::Keyword(Keyword::Native) => "native".to_string(),
            _ => return None,
        };

        Some(Identifier {
            name,
            span: self.span(),
        })
    }

    /// Reads what ends a decorator: a comma before another on the same
    /// line, or a new line. A decorator straight after another on its line
    /// is missing the comma between them, as fields would be.
    fn end_decorator(&mut self, decorator: &Decorator) -> ParseResult<()> {
        if self.check(&TokenKind::Comma) {
            let comma = self.span();
            self.advance();

            if !self.check(&TokenKind::At) {
                let example = match decorator.name.name.as_str() {
                    "io" => "@export, @io".to_string(),
                    _ => format!("{}, @io", decorator.text()),
                };

                let message = format!(
                    "`{},` needs another decorator after it on the same line, such as `{example}`",
                    decorator.text()
                );
                return Err(Diagnostic::new(message, comma));
            }

            if self.peek().newline_before {
                let next = match &self.peek_nth(1).kind {
                    TokenKind::Identifier(name) => format!("@{name}"),
                    _ => "@io".to_string(),
                };

                let message = format!(
                    "decorators on separate lines need no comma: take it off `{},`, or write \
                     `{}, {next}` on one line",
                    decorator.text(),
                    decorator.text()
                );
                return Err(Diagnostic::new(message, comma));
            }

            return Ok(());
        }

        // The old `@io @signature` is told about `signature` instead.
        let old_signature =
            matches!(&self.peek_nth(1).kind, TokenKind::Identifier(name) if name == "signature");

        if self.check(&TokenKind::At) && !self.peek().newline_before && !old_signature {
            self.missing_comma = Some(self.span());

            let message = match self.line_with_comma() {
                Some(line) => {
                    format!("decorators on the same line are separated by commas: `{line}`")
                }
                None => "decorators on the same line are separated by commas".to_string(),
            };

            return Err(Diagnostic::new(message, self.span()));
        }

        Ok(())
    }

    /// The error for decorators written on the same line as the declaration
    /// they're on, as in `@export fn total()`, showing them on their own.
    fn decorators_on_declaration_line(&self, decorators: &[Decorator]) -> Option<Diagnostic> {
        let next = self.peek();

        if decorators.is_empty() || next.newline_before || next.kind == TokenKind::EndOfFile {
            return None;
        }

        let written: Vec<String> = (decorators.iter())
            .filter(|d| d.name.span.line == next.span.line)
            .map(Decorator::text)
            .collect();

        let declaration = self.declaration_start();

        let message = match written.as_slice() {
            [one] => format!("`{one}` goes on its own line above {declaration}"),
            _ => format!(
                "decorators go on their own line above {declaration}, separated by commas: `{}`",
                written.join(", ")
            ),
        };

        Some(Diagnostic::new(message, next.span))
    }

    /// How the declaration at the next token starts, in backticks, such as
    /// `` `fn total` `` or `` `let mut count` ``, or "the declaration" when
    /// it doesn't start with a word and a name.
    fn declaration_start(&self) -> String {
        let mut words: Vec<String> = Vec::new();
        let mut at = self.position;

        while let Some(token) = self.tokens.get(at) {
            if at > self.position && token.newline_before {
                break;
            }

            let word = match &token.kind {
                TokenKind::Keyword(keyword) => keyword.as_str().to_string(),
                TokenKind::Identifier(name) => name.clone(),
                _ => break,
            };

            let is_name = matches!(token.kind, TokenKind::Identifier(_)) && !words.is_empty();
            words.push(word);
            at += 1;

            if is_name && !(words.len() == 2 && words[1] == "mut") {
                return format!("`{}`", words.join(" "));
            }
        }

        "the declaration".to_string()
    }

    /// The error for the old `@signature fn Handler(...)` at `at`, showing
    /// the `signature` line that replaced it with the function's own name,
    /// parameters and result, read from the tokens after any other
    /// decorators. The parser stays where it is, since this ends the parse.
    fn old_signature(&self, at: crate::span::Span) -> Diagnostic {
        let mut start = self.position;

        // Skip any decorators still to come, such as the `@io` of
        // `@signature, @io`, with their arguments and commas.
        while self
            .tokens
            .get(start)
            .is_some_and(|t| matches!(t.kind, TokenKind::At | TokenKind::Comma))
        {
            if self.tokens[start].kind == TokenKind::Comma {
                start += 1;
                continue;
            }

            start += 2;

            if self
                .tokens
                .get(start)
                .is_some_and(|t| t.kind == TokenKind::LeftParen)
            {
                let mut depth = 0;

                while let Some(token) = self.tokens.get(start) {
                    start += 1;

                    match token.kind {
                        TokenKind::LeftParen => depth += 1,
                        TokenKind::RightParen => depth -= 1,
                        _ => {}
                    }

                    if depth == 0 {
                        break;
                    }
                }
            }
        }

        let written = (self.tokens.get(start))
            .filter(|t| t.kind == TokenKind::Keyword(Keyword::Fn))
            .and_then(|_| self.signature_text(start + 1));

        let line = written.unwrap_or_else(|| "Handler(request: Request): Response".to_string());
        let message = format!(
            "`@signature` was removed from Croft: a named signature is a type, so it has its \
             own keyword: write `signature {line}`"
        );

        Diagnostic::new(message, at)
    }

    /// The error for the old `constraint Even(n: Int) { ... }`, at its
    /// `constraint`, showing the `@constraint fn` line that replaced it with
    /// the constraint's own name and parameters, read from the tokens.
    fn old_constraint(&self) -> Diagnostic {
        let written = (self.signature_text(self.position + 1))
            .map(|text| parameters_only(&text))
            .unwrap_or_else(|| "Even(n: Int)".to_string());

        let message = format!(
            "`constraint` was removed from Croft: a constraint is a function the checker \
             calls, so write `fn {written}: Bool {{ ... }}` with `@constraint` on the line above"
        );

        Diagnostic::new(message, self.span())
    }

    /// A function's signature as written from token `start`, its name, up
    /// to its body or the next declaration, on one line: `Handler(request:
    /// Request): Response`. Nothing when no name starts there.
    fn signature_text(&self, start: usize) -> Option<String> {
        if !matches!(self.tokens.get(start)?.kind, TokenKind::Identifier(_)) {
            return None;
        }

        let mut end = start + 1;
        let mut depth = 0i32;

        while let Some(token) = self.tokens.get(end) {
            match token.kind {
                TokenKind::LeftParen | TokenKind::LeftBracket => depth += 1,
                TokenKind::RightParen | TokenKind::RightBracket => depth -= 1,
                TokenKind::LeftBrace | TokenKind::EndOfFile if depth <= 0 => break,
                _ if depth <= 0 && token.newline_before => break,
                _ => {}
            }

            end += 1;
        }

        let from = self.offset_of(self.tokens[start].span)?;
        let to = self.offset_of(self.tokens.get(end)?.span)?;
        let lines = self.source.get(from..to)?.lines();
        let code: Vec<&str> = lines
            .map(|line| line.split("//").next().unwrap_or(""))
            .collect();
        let mut text = code
            .join(" ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");

        for (spaced, tight) in [("( ", "("), (" )", ")"), (",)", ")")] {
            text = text.replace(spaced, tight);
        }

        Some(text)
    }

    /// The byte offset in the source where `span` starts.
    fn offset_of(&self, span: crate::span::Span) -> Option<usize> {
        let mut offset = 0;

        for (number, line) in self.source.split('\n').enumerate() {
            if number + 1 == span.line as usize {
                let column: usize = (line.chars().take(span.column as usize - 1))
                    .map(char::len_utf8)
                    .sum();

                return Some(offset + column);
            }

            offset += line.len() + 1;
        }

        None
    }

    /// A `fn` with the decorators above it, which say what it is: a port
    /// function, with no body, or a function with one.
    fn parse_decorated_function(
        &mut self,
        module: &str,
        decorators: &[Decorator],
    ) -> ParseResult<ContextItem> {
        let mut function = self.parse_function(Owner::Context(module))?;
        function.decorators = decorators.to_vec();

        let kinds: Vec<&Decorator> = (decorators.iter())
            .filter(|d| FUNCTION_KINDS.contains(&d.name.name.as_str()))
            .collect();

        if let [first, second, ..] = kinds.as_slice() {
            let message = format!(
                "a function can't be both `@{}` and `@{}`",
                first.name.name, second.name.name
            );

            return Err(Diagnostic::new(message, second.name.span));
        }

        let name = &function.name.name;

        if let Some(error) = misplaced_extern(&function, &kinds) {
            return Err(error);
        }

        if function.has("port") {
            if let Some(body) = &function.body {
                let message = format!(
                    "a port function has no body, since each target's adapter gives it one: \
                     take the braces off `{name}`, and put any rule they held on a parameter \
                     with `&`, as in `high: Int & AtLeast(low)`"
                );

                return Err(Diagnostic::new(message, body.span));
            }

            if !function.type_parameters.is_empty() {
                let message = format!("port function `{name}` can't have type parameters");
                return Err(Diagnostic::new(message, function.name.span));
            }
        }

        if function.body.is_none() && !function.has("port") {
            let message = format!(
                "`{name}` has no body: write it in braces after the signature, \
                 `fn {name}(...) {{ ... }}`, put `@port` above it for a port function, \
                 or write `signature` in place of `fn` for a named signature"
            );

            return Err(Diagnostic::new(message, function.name.span));
        }

        if function.has("task") && function.return_type.is_some() {
            let message = format!("task `{name}` gives back nothing, so it has no result type");
            return Err(Diagnostic::new(message, function.name.span));
        }

        Ok(ContextItem::Function(function))
    }

    /// `let mut score: Int & Range(0, 999) = 0` at module level: a value
    /// the module's functions may change. A module's own values that never
    /// change are constants.
    fn parse_module_let(&mut self) -> ParseResult<crate::ast::ConstDecl> {
        let doc = self.doc();
        let span = self.span();

        self.expect_keyword(Keyword::Let)?;

        if !self.check_word("mut") {
            let message = "a module-level `let` needs `mut`: write `let mut` for a value its \
                           functions change, or `const` for one that never changes";
            return Err(Diagnostic::new(message, span));
        }

        self.advance();

        let name = self.expect_identifier()?;

        if !self.check(&TokenKind::Colon) {
            let message = format!(
                "a module's `let mut` says its type: `let mut {}: Int = ...`",
                name.name
            );

            return Err(Diagnostic::new(message, self.span()));
        }

        self.advance();

        let ty = self.parse_type()?;
        let constraints = self.parse_constraints()?;

        self.expect(&TokenKind::Equal)?;

        let value = self.parse_expression()?;

        Ok(crate::ast::ConstDecl {
            doc,
            name,
            ty,
            constraints,
            value,
            mutable: true,
        })
    }

    /// `import { EnemyId, Room.EnemyDefeated } from Dungeon`
    pub(super) fn parse_import(&mut self) -> ParseResult<ImportDecl> {
        self.expect_keyword(Keyword::Import)?;

        let names = self.parse_imported_names()?;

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
        ContextItem::Channel(channel) => &channel.name,
    };

    Some(name)
}

/// A signature's text up to the bracket that closes its parameters, so
/// `Even(n: Int) = n % 2 == 0` is `Even(n: Int)`.
fn parameters_only(text: &str) -> String {
    let mut depth = 0;

    for (index, c) in text.char_indices() {
        match c {
            '(' | '[' | '<' => depth += 1,
            ')' | ']' | '>' => depth -= 1,
            _ => {}
        }

        if c == ')' && depth == 0 {
            return text[..=index].to_string();
        }
    }

    text.to_string()
}

/// Whether `name` can name a module: lowercase letters, digits and
/// underscores, starting with a letter.
pub fn is_module_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_lowercase())
        && (name.chars()).all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// Whether `kind` is the identifier `word`.
fn is_word(kind: &TokenKind, word: &str) -> bool {
    matches!(kind, TokenKind::Identifier(name) if name == word)
}

/// The error for `@extern` on a function C outside the program can't call
/// by one C name: a port, adapter, named signature or task, which have no
/// body of their own for it to call or run some other way, or a generic
/// function, which is written once for each type it's used with.
fn misplaced_extern(
    function: &crate::ast::FunctionDecl,
    kinds: &[&Decorator],
) -> Option<Diagnostic> {
    let decorator = function.decorator("extern")?;
    let name = &function.name.name;

    if let Some(kind) = kinds.first() {
        let kind = &kind.name.name;
        let article = match kind.as_str() {
            "adapter" => "an",
            _ => "a",
        };

        let message = format!(
            "`@extern` can't go on {article} `@{kind}` function: C outside the program can only \
             call a plain function with a body, such as `fn {name}(...) {{ ... }}`"
        );

        return Some(Diagnostic::new(message, decorator.name.span));
    }

    if !function.type_parameters.is_empty() {
        let message = format!(
            "`@extern` function `{name}` can't have type parameters: C outside the program \
             calls it by one C name, and a generic function has one for each type it's used with"
        );

        return Some(Diagnostic::new(message, function.name.span));
    }

    None
}

/// The named arguments `@adapter` takes after its port.
const ADAPTER_ARGUMENTS: [&str; 3] = ["native", "assembly", "libraries"];

/// The error for the named arguments of `@adapter(port, ...)`, if any is
/// wrong: each is `native:`, `assembly:` or `libraries:`, written once,
/// holding a string or a list of strings. `port` is the port it names, for the
/// examples.
fn adapter_c_error(port: &Expr, named: &[NamedArgument]) -> Option<Diagnostic> {
    let port = port.text();

    for (at, argument) in named.iter().enumerate() {
        let name = argument.name.name.as_str();

        if !ADAPTER_ARGUMENTS.contains(&name) {
            let message = format!(
                "`@adapter` has no `{name}:`: it takes the port it fills, then `native:` for its C \
                 files, `assembly:` for its assembly files and `libraries:` for the C libraries \
                 they call, as in \
                 `@adapter({port}, native: [\"desktop.c\"], libraries: [\"sdl3\"])`"
            );

            return Some(Diagnostic::new(message, argument.name.span));
        }

        if named[..at].iter().any(|earlier| earlier.name.name == name) {
            let example = match name {
                "native" => "put every file in one list, as in `native: [\"a.c\", \"b.c\"]`",
                "assembly" => "put every file in one list, as in `assembly: [\"a.s\", \"b.s\"]`",
                _ => "put every library in one list, as in `libraries: [\"sdl3\", \"m\"]`",
            };

            let message =
                format!("`{name}:` is written twice on `@adapter({port}, ...)`: {example}");
            return Some(Diagnostic::new(message, argument.name.span));
        }

        if !is_strings(&argument.value) {
            let message = match name {
                "native" => {
                    "`native:` takes a file's path in quotes, or a list of them, such as \
                             `native: \"desktop.c\"` or `native: [\"desktop.c\", \"art.c\"]`"
                }
                "assembly" => {
                    "`assembly:` takes a file's path in quotes, or a list of them, such as \
                     `assembly: \"beep.s\"` or `assembly: [\"cells.s\", \"map.s\"]`"
                }
                _ => {
                    "`libraries:` takes a C library's name in quotes, or a list of them, such as \
                      `libraries: \"sdl3\"` or `libraries: [\"sdl3\", \"m\"]`"
                }
            };

            return Some(Diagnostic::new(message, argument.value.span));
        }
    }

    None
}

/// Whether `value` is a plain string, or a list of them.
fn is_strings(value: &Expr) -> bool {
    match &value.kind {
        ExprKind::String(_) => true,
        ExprKind::List(items) => {
            (items.iter()).all(|item| matches!(item.kind, ExprKind::String(_)))
        }
        _ => false,
    }
}

/// The error for a decorator whose named arguments come before its port,
/// `@adapter(native: "desktop.c", engine.screen_clear)`, naming the port
/// when it's written.
fn port_first(port: Option<&Expr>, named: &[NamedArgument]) -> String {
    let port = port.map_or("engine.port".to_string(), Expr::text);

    let native = (named.iter())
        .find(|argument| argument.name.name == "native")
        .map_or("[\"desktop.c\"]".to_string(), |argument| {
            match &argument.value.kind {
                ExprKind::List(_) => argument.value.text(),
                _ => format!("[{}]", argument.value.text()),
            }
        });

    format!(
        "`@adapter` names the port it fills first, then `native:` and `libraries:`, as in \
         `@adapter({port}, native: {native})`"
    )
}
