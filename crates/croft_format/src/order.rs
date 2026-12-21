//! Moving a service's `calls` to the top, where they go by convention.
//!
//! The compiler reads them anywhere among a service's operations; the
//! formatter puts them first so a reader finds them in one place, straight
//! under the service's header line or opening brace, then a blank line
//! before the rest. Each moves as whole lines, together with the comment
//! lines directly above it and the comment that ends its last line, and the
//! rest keeps the order it was written in.
//!
//! A service whose `calls` are already at the top is left exactly as
//! written. One where a list shares a line with something else, or the
//! opening brace has an operation after it on the same line, is left alone
//! too, since moving whole lines would carry the other code along.

use std::collections::HashSet;

use croft_syntax::keyword::Keyword;
use croft_syntax::lexer::{tokenize_with_comments, TokenizedSource};
use croft_syntax::token::{Token, TokenKind};
use croft_syntax::{Diagnostic, SourceId};

/// Gives back the source with every service's `calls` moved to the top, or
/// `None` when they all are already. The source must parse.
pub(crate) fn put_lists_first(source: &str) -> Result<Option<String>, Diagnostic> {
    let mut text = source.to_string();
    let mut changed = false;

    // Each round orders one block, so a file needs at most one round per
    // block; this bound only stops a formatter bug from looping.
    for _ in 0..256 {
        let tokenized = tokenize_with_comments(&text, SourceId(0))?;
        let blocks = find_blocks(&tokenized.tokens);

        let moved = (blocks.iter())
            .filter(|block| block.out_of_order)
            .find_map(|block| move_lists(&text, &tokenized, block));

        let Some(moved) = moved else {
            return Ok(changed.then_some(text));
        };

        text = moved;
        changed = true;
    }

    Ok(changed.then_some(text))
}

/// One `calls { ... }`, or `calls { ... } from X`, in a service.
#[derive(Debug, Clone)]
struct ListItem {
    /// Its first and last token, by index.
    first: usize,
    last: usize,
}

/// A service, in braces or under a header line.
#[derive(Debug, Clone)]
struct Block {
    /// The last token of the line that opens it: its `{`, or its name.
    opener: usize,
    /// Its `}`, by index, or `None` for a header line, which runs to the
    /// end of the file.
    closer: Option<usize>,
    /// Its own lists, in the order written.
    items: Vec<ListItem>,
    /// Whether a list comes after something it goes above.
    out_of_order: bool,
}

/// Finds every service in the file, with its lists.
fn find_blocks(tokens: &[Token]) -> Vec<Block> {
    let end = tokens.len().saturating_sub(1);
    let mut blocks = Vec::new();
    let mut depth = 0usize;
    let mut index = 0;

    while index < end {
        let kind = &tokens[index].kind;

        if depth == 0 && *kind == TokenKind::Keyword(Keyword::Service) {
            index = read_block(tokens, index, &mut blocks);
            continue;
        }

        depth = step_depth(kind, depth);
        index += 1;
    }

    blocks
}

/// Reads the service whose keyword is at `start`, adding it to `blocks`.
/// Gives back the index after it.
fn read_block(tokens: &[Token], start: usize, blocks: &mut Vec<Block>) -> usize {
    let end = tokens.len().saturating_sub(1);
    let name = start + 1;
    let braced = tokens[name + 1].kind == TokenKind::LeftBrace && !tokens[name + 1].newline_before;
    let opener = if braced { name + 1 } else { name };

    let mut block = Block {
        opener,
        closer: None,
        items: Vec::new(),
        out_of_order: false,
    };

    let position = blocks.len();
    blocks.push(block.clone());

    let mut other_seen = false;
    let mut depth = 0usize;
    let mut index = opener + 1;

    while index < end {
        let token = &tokens[index];

        if depth == 0 && braced && token.kind == TokenKind::RightBrace {
            block.closer = Some(index);
            index += 1;
            break;
        }

        if depth == 0 {
            if token.kind == TokenKind::Keyword(Keyword::Calls) {
                let last = list_end(tokens, index);

                if other_seen {
                    block.out_of_order = true;
                }

                block.items.push(ListItem { first: index, last });
                index = last + 1;
                continue;
            }

            other_seen = true;
        }

        depth = step_depth(&token.kind, depth);
        index += 1;
    }

    blocks[position] = block;

    index
}

/// The source with the block's lists moved to its top, or `None` when one
/// of them, or the block's opening or closing line, shares a line with
/// other code, so whole lines can't be moved.
fn move_lists(text: &str, tokenized: &TokenizedSource, block: &Block) -> Option<String> {
    let tokens = &tokenized.tokens;
    let end_line = |index: usize| {
        let range = tokenized.ranges[index].clone();
        tokens[index].span.line as usize + text[range].matches('\n').count()
    };
    let starts_line = |index: usize| {
        let token = &tokens[index];
        token.newline_before || token.kind == TokenKind::EndOfFile
    };

    let apart = starts_line(block.opener + 1)
        && block.closer.is_none_or(starts_line)
        && (block.items.iter()).all(|item| starts_line(item.first) && starts_line(item.last + 1));

    if !apart {
        return None;
    }

    let mut lines: Vec<&str> = text.split('\n').collect();

    if text.ends_with('\n') {
        lines.pop();
    }

    // Lines are counted from 1, as spans count them.
    let opener_line = end_line(block.opener);
    let body_end = block
        .closer
        .map_or(lines.len() + 1, |closer| tokens[closer].span.line as usize);

    let mut covered = HashSet::new();

    for (index, token) in tokens.iter().enumerate() {
        if token.kind != TokenKind::EndOfFile {
            covered.extend(token.span.line as usize..=end_line(index));
        }
    }

    let comment_lines: HashSet<usize> = (tokenized.comments.iter())
        .flat_map(|comment| comment.span.line as usize..=comment.end_line() as usize)
        .filter(|line| !covered.contains(line))
        .collect();

    let items = &block.items;

    let mut moved_lines = HashSet::new();
    let mut moved = Vec::new();

    for item in items {
        let mut start = tokens[item.first].span.line as usize;

        while start - 1 > opener_line && comment_lines.contains(&(start - 1)) {
            start -= 1;
        }

        for line in start..=end_line(item.last) {
            moved_lines.insert(line);
            moved.push(lines[line - 1]);
        }
    }

    let is_blank = |line: usize| lines[line - 1].trim().is_empty();
    let body = opener_line + 1..body_end;
    let leading_blank = body.start < body.end && is_blank(body.start);

    let mut rest: Vec<&str> = body
        .filter(|line| !moved_lines.contains(line))
        .skip_while(|line| is_blank(*line))
        .map(|line| lines[line - 1])
        .collect();

    let mut ordered: Vec<&str> = lines[..opener_line].to_vec();

    if leading_blank {
        ordered.push("");
    }

    ordered.append(&mut moved);

    if !rest.is_empty() {
        ordered.push("");
    }

    ordered.append(&mut rest);
    ordered.extend_from_slice(&lines[(body_end - 1).min(lines.len())..]);

    let mut result = ordered.join("\n");
    result.push('\n');

    Some(result)
}

/// The last token of the list starting at `start`: the `}` after its names,
/// or for `calls` the name after `from` on the same line.
fn list_end(tokens: &[Token], start: usize) -> usize {
    let mut depth = 0usize;
    let mut index = start + 1;

    while index < tokens.len() - 1 {
        depth = step_depth(&tokens[index].kind, depth);

        if depth == 0 {
            break;
        }

        index += 1;
    }

    let is_from = |token: &Token| {
        matches!(&token.kind, TokenKind::Identifier(word) if word == "from")
            && !token.newline_before
    };

    if tokens[start].kind != TokenKind::Keyword(Keyword::Calls) || !is_from(&tokens[index + 1]) {
        return index;
    }

    index += 2;

    while tokens[index + 1].kind == TokenKind::Dot
        && matches!(tokens[index + 2].kind, TokenKind::Identifier(_))
    {
        index += 2;
    }

    index
}

/// The bracket depth after a token.
fn step_depth(kind: &TokenKind, depth: usize) -> usize {
    match kind {
        TokenKind::LeftBrace | TokenKind::LeftParen | TokenKind::LeftBracket => depth + 1,
        TokenKind::RightBrace | TokenKind::RightParen | TokenKind::RightBracket => {
            depth.saturating_sub(1)
        }
        _ => depth,
    }
}
