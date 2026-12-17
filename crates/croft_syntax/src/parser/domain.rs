//! `domain Game { contexts { Scoring uses Dungeon }, import { ... } from X, calls { Keyboard } } = { ... }`

use super::{ParseResult, Parser};
use crate::ast::{ContextUse, DomainDecl, Identifier};
use crate::keyword::Keyword;
use crate::span::Diagnostic;
use crate::token::TokenKind;

impl Parser {
    /// The domain: its context map, imports and called ports in braces, then
    /// its body after `=`.
    pub(super) fn parse_domain(&mut self) -> ParseResult<DomainDecl> {
        let doc = self.doc();

        self.expect_keyword(Keyword::Domain)?;

        let name = self.expect_identifier()?;

        self.expect(&TokenKind::LeftBrace)?;

        let (mut contexts, mut relations) = (Vec::new(), Vec::new());
        let (mut imports, mut calls) = (Vec::new(), Vec::new());

        while !self.eat(&TokenKind::RightBrace) {
            self.reject_uses()?;
            self.reject_old_term_list()?;

            if self.check_word("contexts") {
                self.advance();
                self.parse_context_map(&mut contexts, &mut relations)?;
            } else if self.check_keyword(Keyword::Import) {
                imports.push(self.parse_import()?);
            } else if self.check_keyword(Keyword::Calls) {
                calls.extend(self.parse_calls()?);
            } else {
                return Err(self.unexpected("`contexts`, `import` or `calls`"));
            }

            self.end_item(&TokenKind::RightBrace, "items")?;
        }

        self.expect(&TokenKind::Equal)?;

        let body = self.parse_expression()?;

        Ok(DomainDecl {
            doc,
            name,
            contexts,
            relations,
            imports,
            calls,
            body,
        })
    }

    /// `{ Scoring uses Dungeon, Platform uses Dungeon, Settings }`: each item
    /// names a context, and with `uses` the context upstream of it.
    fn parse_context_map(
        &mut self,
        contexts: &mut Vec<Identifier>,
        relations: &mut Vec<ContextUse>,
    ) -> ParseResult<()> {
        self.expect(&TokenKind::LeftBrace)?;

        while !self.eat(&TokenKind::RightBrace) {
            let downstream = self.context_name()?;

            if self.check(&TokenKind::Arrow) {
                return Err(self.old_arrow(downstream));
            }

            contexts.push(downstream.clone());

            if self.check_word("uses") {
                self.advance();

                let upstream = self.context_name()?;
                contexts.push(upstream.clone());

                if self.check_word("uses") {
                    return Err(self.chained_uses(&downstream, &upstream));
                }

                relations.push(ContextUse {
                    downstream,
                    upstream,
                });
            }

            self.end_item(&TokenKind::RightBrace, "contexts")?;
        }

        Ok(())
    }

    /// A context's name in the map, which has dots when it's a package's,
    /// such as `Money.Pricing`. It's kept as one name, placed where it starts.
    fn context_name(&mut self) -> ParseResult<Identifier> {
        let path = self.parse_path()?;
        let span = path.span();

        Ok(Identifier {
            name: path.text(),
            span,
        })
    }

    /// `Routing -> Shipping`, the old way to write the map: the error shows
    /// each arrow as the `uses` line that replaces it.
    fn old_arrow(&mut self, first: Identifier) -> Diagnostic {
        let span = self.span();
        let mut chain = vec![first.name];

        while self.eat(&TokenKind::Arrow) {
            let Ok(next) = self.expect_identifier() else {
                break;
            };

            chain.push(next.name);
        }

        let written = chain.join(" -> ");
        let lines: Vec<String> = (chain.windows(2))
            .map(|pair| format!("`{} uses {}`", pair[1], pair[0]))
            .collect();
        let message = format!(
            "the context map names the context that uses another first: write {} instead of `{written}`",
            lines.join(" and "),
        );

        Diagnostic::new(message, span)
    }

    /// `Reports uses Scoring uses Dungeon`: one `uses` per line.
    fn chained_uses(&mut self, downstream: &Identifier, upstream: &Identifier) -> Diagnostic {
        let span = self.span();
        self.advance();

        let next = match self.expect_identifier() {
            Ok(next) => next.name,
            Err(_) => "Other".to_string(),
        };

        let message = format!(
            "write one `uses` per line: `{} uses {}` and `{} uses {next}`",
            downstream.name, upstream.name, upstream.name,
        );

        Diagnostic::new(message, span)
    }
}
