//! Putting each declaration's decorators in order.
//!
//! The order is `@export`, `@extern`, `@constraint`, `@port`,
//! `@adapter(...)`, `@task`, `@io`. Decorators keep the lines they were
//! written on: one line stays one line, and several lines stay as many,
//! each holding as many decorators as before.
//!
//! - On one line, the decorators are put in order along it.
//! - On several lines with one decorator each, the lines are put in order,
//!   and a comment directly above a line, or at its end, moves with it.
//! - On several lines where some hold more than one, the whole set is put
//!   in order and handed out to the lines again, as many to each as it had.
//!   When such a group has a comment between or after its lines, there's no
//!   telling which decorator it's about, so the decorators are only put in
//!   order along each line, and the lines stay where they are.
//!
//! A decorator whose arguments run over several lines, such as
//! `@adapter(` with its port and `native:` files below it and `)` on a
//! line of its own, moves as one line would.
//!
//! A comment above the first decorator is the declaration's doc, so it
//! stays above them all, and lines aren't moved when that would put
//! another comment there. A group with a blank line or a `/* */` comment
//! inside it, or a comment between its last decorator and the declaration,
//! is left as it was.
//!
//! This works on text the formatter has already laid out, so every
//! decorator line starts at the start of its line with `@`.

use croft_syntax::lexer::tokenize_with_comments;
use croft_syntax::token::TokenKind;
use croft_syntax::SourceId;

/// The decorators in the order `croft fmt` writes them.
const ORDER: [&str; 7] = [
    "export",
    "extern",
    "constraint",
    "port",
    "adapter",
    "task",
    "io",
];

/// One line of decorators, with the comment lines directly above it. A
/// decorator whose arguments run over several lines is one line here,
/// holding its lines joined by line breaks.
struct Line<'a> {
    /// The `//` comment lines between the line above and this one.
    comments: Vec<&'a str>,
    /// Each decorator on the line as written, such as `@adapter(console.print)`.
    decorators: Vec<String>,
    /// The comment at the end of the line, with the space before it.
    trailing: &'a str,
}

impl Line<'_> {
    /// The line written out with `decorators` on it.
    fn written(&self, decorators: &[&String]) -> String {
        let decorators: Vec<&str> = decorators.iter().map(|d| d.as_str()).collect();

        format!("{}{}", decorators.join(", "), self.trailing)
    }
}

/// `formatted` with every declaration's decorators in order, or `None` when
/// it has none to move.
pub(crate) fn order_decorators(formatted: &str) -> Option<String> {
    let starts = decorator_lines(formatted)?;
    let lines: Vec<&str> = formatted.lines().collect();
    let mut ordered: Vec<String> = Vec::new();
    let mut at = 0;
    let mut changed = false;

    while at < lines.len() {
        if !starts.contains(&at) {
            ordered.push(lines[at].to_string());
            at += 1;
            continue;
        }

        let (group, end) = read_group(&lines, &starts, at);

        match group.and_then(|group| order_group(&group)) {
            Some(written) => {
                changed |= written.iter().zip(&lines[at..end]).any(|(a, b)| a != b);
                ordered.extend(written);
            }
            None => ordered.extend(lines[at..end].iter().map(|line| line.to_string())),
        }

        at = end;
    }

    if !changed {
        return None;
    }

    let mut text = ordered.join("\n");
    text.push('\n');

    Some(text)
}

/// The indexes of the lines that start with a decorator at the top level,
/// counted from 0. Nothing when the text doesn't read.
fn decorator_lines(formatted: &str) -> Option<Vec<usize>> {
    let tokenized = tokenize_with_comments(formatted, SourceId(0)).ok()?;
    let mut depth = 0i32;
    let mut starts = Vec::new();
    let mut first = true;

    for token in &tokenized.tokens {
        match token.kind {
            TokenKind::LeftParen | TokenKind::LeftBracket | TokenKind::LeftBrace => depth += 1,
            TokenKind::RightParen | TokenKind::RightBracket | TokenKind::RightBrace => depth -= 1,
            TokenKind::At if depth == 0 && (token.newline_before || first) => {
                starts.push(token.span.line as usize - 1);
            }
            _ => {}
        }

        first = false;
    }

    Some(starts)
}

/// The run of decorator lines starting at line `start`, with the comment
/// lines between them, and the index of the line after the run. The run
/// is `None` when it can't be put in order safely.
fn read_group<'a>(
    lines: &[&'a str],
    starts: &[usize],
    start: usize,
) -> (Option<Vec<Line<'a>>>, usize) {
    let mut group: Vec<Line> = Vec::new();
    let mut comments: Vec<&str> = Vec::new();
    let mut at = start;
    let mut end = start;
    let mut safe = true;

    while at < lines.len() {
        let line = lines[at];

        if starts.contains(&at) {
            match split_line(line) {
                Some((decorators, trailing, 0)) => group.push(Line {
                    comments: std::mem::take(&mut comments),
                    decorators: decorators.into_iter().map(str::to_string).collect(),
                    trailing,
                }),
                // A decorator alone on its line whose brackets close on a
                // later line, on a `)` of its own, moves as one.
                Some((decorators, "", open)) if decorators.len() == 1 => {
                    match closing_line(lines, at, open) {
                        Some(close) => {
                            let whole = lines[at..=close].join("\n");

                            group.push(Line {
                                comments: std::mem::take(&mut comments),
                                decorators: vec![whole],
                                trailing: "",
                            });

                            at = close;
                        }
                        None => safe = false,
                    }
                }
                _ => safe = false,
            }

            at += 1;
            end = at;
            continue;
        }

        if line.starts_with("//") {
            comments.push(line);
            at += 1;
            continue;
        }

        if line.trim_start().starts_with("/*") {
            safe = false;
        }

        break;
    }

    // A comment between the last decorator and the declaration belongs to
    // neither, so the group stays as it was.
    if !comments.is_empty() {
        safe = false;
    }

    (safe.then_some(group), end)
}

/// The line after a decorator's opening line, `start`, where its
/// brackets close, when that line is `)` and nothing else. `open` is how
/// many brackets the opening line left open.
fn closing_line(lines: &[&str], start: usize, open: i32) -> Option<usize> {
    let mut depth = open;

    for (at, line) in lines.iter().enumerate().skip(start + 1) {
        depth += bracket_change(line)?;

        if depth == 0 {
            return (line.trim() == ")").then_some(at);
        }

        if depth < 0 {
            return None;
        }
    }

    None
}

/// How many brackets `line` opens, less those it closes, leaving out those
/// inside strings and after a `//` comment. `None` when a string doesn't
/// end on the line.
fn bracket_change(line: &str) -> Option<i32> {
    let mut depth = 0;
    let mut characters = line.char_indices();

    while let Some((index, c)) = characters.next() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            '"' => skip_string(&mut characters)?,
            '/' if line[index..].starts_with("//") => break,
            _ => {}
        }
    }

    Some(depth)
}

/// Moves `characters` past the end of a string whose opening quote was
/// just read, or gives `None` when it doesn't end on the line.
fn skip_string(characters: &mut std::str::CharIndices) -> Option<()> {
    while let Some((_, c)) = characters.next() {
        match c {
            '\\' => {
                characters.next();
            }
            '"' => return Some(()),
            _ => {}
        }
    }

    None
}

/// The decorators on a laid-out line, each as written, the comment at its
/// end with the space before it, and how many brackets it leaves open for
/// a later line to close. `None` when the line holds anything else, such
/// as the declaration.
fn split_line(line: &str) -> Option<(Vec<&str>, &str, i32)> {
    let mut decorators = Vec::new();
    let mut depth = 0i32;
    let mut item_start = 0;
    let mut code_end = line.len();
    let mut characters = line.char_indices();

    while let Some((index, c)) = characters.next() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => {
                decorators.push(line[item_start..index].trim());
                item_start = index + 1;
            }
            '/' if line[index..].starts_with("//") => {
                code_end = index;
                break;
            }
            '"' => skip_string(&mut characters)?,
            '\'' => return None,
            _ => {}
        }
    }

    decorators.push(line[item_start..code_end].trim());

    let code = line[..code_end].trim_end();
    let trailing = &line[code.len()..];

    let readable = (decorators.iter()).all(|d| d.starts_with('@') && rank(d).is_some());

    readable.then_some((decorators, trailing, depth))
}

/// Where the decorator `@name` or `@name(...)` comes in the order.
fn rank(decorator: &str) -> Option<usize> {
    let name = decorator.strip_prefix('@')?;
    let name = name.split('(').next()?.trim();

    ORDER.iter().position(|known| *known == name)
}

/// The group's lines written out in order, or `None` when it has nothing
/// to put in order.
fn order_group(group: &[Line]) -> Option<Vec<String>> {
    let by_rank = |d: &&String| rank(d).unwrap_or(ORDER.len());

    if group.is_empty() {
        return None;
    }

    let has_comments =
        (group.iter()).any(|line| !line.comments.is_empty() || !line.trailing.is_empty());
    let one_each = group.iter().all(|line| line.decorators.len() == 1);
    let mut written: Vec<String> = Vec::new();

    if group.len() > 1 && one_each {
        let mut lines: Vec<&Line> = group.iter().collect();
        lines.sort_by_key(|line| by_rank(&&line.decorators[0]));

        // A comment moved above the first decorator would become the
        // declaration's doc, so that group stays as it was.
        if !lines[0].comments.is_empty() {
            return None;
        }

        for line in lines {
            written.extend(line.comments.iter().map(|comment| comment.to_string()));
            let decorators: Vec<&String> = line.decorators.iter().collect();
            written.push(line.written(&decorators));
        }

        return Some(written);
    }

    if group.len() > 1 && !has_comments {
        let mut all: Vec<&String> = (group.iter())
            .flat_map(|line| line.decorators.iter())
            .collect();
        all.sort_by_key(by_rank);

        let mut rest = all.as_slice();

        for line in group {
            let (taken, left) = rest.split_at(line.decorators.len());
            written.push(line.written(taken));
            rest = left;
        }

        return Some(written);
    }

    for line in group {
        let mut decorators: Vec<&String> = line.decorators.iter().collect();
        decorators.sort_by_key(by_rank);

        written.extend(line.comments.iter().map(|comment| comment.to_string()));
        written.push(line.written(&decorators));
    }

    Some(written)
}

/// Each declaration's decorators, sorted, with the comments around them,
/// and every other line, sorted: what must stay the same when decorators
/// are put in order.
pub(crate) fn pieces(text: &str) -> Vec<String> {
    let starts = decorator_lines(text).unwrap_or_default();
    let mut pieces: Vec<String> = Vec::new();

    for (index, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }

        match split_line(line).filter(|_| starts.contains(&index)) {
            Some((decorators, trailing, _)) => {
                pieces.extend(decorators.iter().map(|d| d.to_string()));

                if !trailing.is_empty() {
                    pieces.push(trailing.trim().to_string());
                }
            }
            None => pieces.push(line.to_string()),
        }
    }

    pieces.sort_unstable();
    pieces
}
