//! What a call takes, shown while its arguments are typed: the signature of
//! the function, operation or built-in method whose brackets the cursor is
//! in, with the argument being typed picked out.
//!
//! Text being typed often doesn't parse, as in `items.fold(`. Then the last
//! check knows nothing of the call, so the project is checked once more
//! with the call's arguments left out, which is enough to know what's called.

use std::path::Path;

use lsp_types::{
    Documentation, MarkupContent, MarkupKind, ParameterInformation, ParameterLabel, SignatureHelp,
    SignatureInformation,
};

use croft_analysis::{Model, Type};

use super::lookup::{self, Found};
use super::session::{ProjectState, Session};

/// The call whose brackets the cursor is in.
#[derive(Debug, PartialEq)]
pub struct Call {
    /// The name called, such as `fold` in `items.fold(`.
    pub name: String,
    /// Where the name starts, as Croft counts lines and columns, from 1.
    pub line: u32,
    pub column: u32,
    /// Which argument the cursor is in, counting from 0.
    pub argument: u32,
    /// Where its `(` is, in bytes.
    open: usize,
    /// The brackets opened before it on its line and not closed, innermost
    /// last, such as the `(` of `Console.print(` in `Console.print(items.fold(`.
    enclosing: Vec<char>,
}

/// A bracket opened and not yet closed.
struct Open {
    bracket: char,
    at: usize,
    line: u32,
    column: u32,
    commas: u32,
}

/// The innermost call whose brackets `line` and `column` are in, if any.
/// Brackets with no name before them, such as a lambda's `(total, item)`,
/// aren't calls, so the call around them is the one shown.
pub fn call_at(text: &str, line: u32, column: u32) -> Option<Call> {
    let mut stack: Vec<Open> = Vec::new();
    let (mut at_line, mut at_column) = (1u32, 1u32);
    let mut chars = text.char_indices().peekable();
    let (mut in_string, mut in_comment, mut escaped) = (false, false, false);
    let mut in_block = false;

    while let Some((at, c)) = chars.next() {
        if (at_line, at_column) >= (line, column) {
            break;
        }

        if c == '\n' {
            (at_line, at_column) = (at_line + 1, 1);
            in_comment = false;
            continue;
        }

        at_column += 1;

        if in_comment {
            continue;
        }

        // A `/* */` comment ends at the first `*/`, on this line or a later one.
        if in_block {
            if c == '*' && chars.peek().is_some_and(|(_, next)| *next == '/') {
                chars.next();
                at_column += 1;
                in_block = false;
            }

            continue;
        }

        if in_string {
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => in_string = false,
                _ => {}
            }

            continue;
        }

        match c {
            '"' => in_string = true,
            '/' if chars.peek().is_some_and(|(_, next)| *next == '/') => in_comment = true,
            '/' if chars.peek().is_some_and(|(_, next)| *next == '*') => {
                chars.next();
                at_column += 1;
                in_block = true;
            }
            '(' | '[' | '{' => stack.push(Open {
                bracket: c,
                at,
                line: at_line,
                column: at_column - 1,
                commas: 0,
            }),
            ')' | ']' | '}' => {
                let opening = match c {
                    ')' => '(',
                    ']' => '[',
                    _ => '{',
                };

                if stack.last().is_some_and(|open| open.bracket == opening) {
                    stack.pop();
                }
            }
            ',' => {
                if let Some(open) = stack.last_mut() {
                    open.commas += 1;
                }
            }
            _ => {}
        }
    }

    if in_comment || in_block || in_string {
        return None;
    }

    let inner = (0..stack.len()).rev().find(|&index| {
        let open = &stack[index];
        open.bracket == '(' && !name_before(text, open.at).is_empty()
    })?;

    let open = &stack[inner];
    let name = name_before(text, open.at);
    let length = name.chars().count() as u32;

    let enclosing = (stack[..inner].iter())
        .filter(|outer| outer.line == open.line && outer.bracket != '{')
        .map(|outer| outer.bracket)
        .collect();

    Some(Call {
        name: name.to_string(),
        line: open.line,
        column: open.column - length,
        argument: open.commas,
        open: open.at,
        enclosing,
    })
}

/// The name written right before byte `at`, if any.
fn name_before(text: &str, at: usize) -> &str {
    let before = &text[..at];
    let start = before
        .char_indices()
        .rev()
        .take_while(|(_, c)| c.is_alphanumeric() || *c == '_')
        .last()
        .map_or(at, |(index, _)| index);

    let name = &before[start..];

    if name.starts_with(|c: char| c.is_ascii_digit()) {
        return "";
    }

    name
}

impl Call {
    /// The text with this call's arguments left out, up to the end of the
    /// cursor's line, and the brackets around it on its line closed, so it
    /// parses: `Console.print(items.fold(0, (t, i) -> ` becomes
    /// `Console.print(items.fold())`.
    fn without_arguments(&self, text: &str, cursor_line: u32, closed: bool) -> String {
        let end_of_line = (text.char_indices())
            .filter(|(_, c)| *c == '\n')
            .nth(cursor_line as usize - 1)
            .map_or(text.len(), |(at, _)| at);

        let closers: String = if closed {
            (self.enclosing.iter().rev())
                .map(|bracket| if *bracket == '(' { ')' } else { ']' })
                .collect()
        } else {
            String::new()
        };

        format!(
            "{}){closers}{}",
            &text[..=self.open],
            &text[end_of_line.max(self.open + 1)..]
        )
    }
}

/// The signature of the call the cursor is in, in the file at `path`, at
/// `line` and `column` of the text the editor has.
pub fn help(session: &mut Session, path: &Path, line: u32, column: u32) -> Option<SignatureHelp> {
    let text = match session.open_text(path) {
        Some(text) => text.to_string(),
        None => session.project_for(path)?.file_at(path)?.text.clone(),
    };

    let call = call_at(&text, line, column)?;

    if let Some(found) = (session.project_for(path)).and_then(|state| signature(state, path, &call))
    {
        return Some(found);
    }

    for closed in [true, false] {
        let repaired = call.without_arguments(&text, line, closed);

        let Some(state) = session.check_text(path, repaired) else {
            continue;
        };

        if let Some(found) = signature(&state, path, &call) {
            return Some(found);
        }
    }

    None
}

/// The signature of `call`, as `state` knows it.
fn signature(state: &ProjectState, path: &Path, call: &Call) -> Option<SignatureHelp> {
    let file = state.file_at(path)?;
    let found = lookup::find_at(state, file.id, call.line, call.column)?;

    let (written, _) = found.written();
    let (label, parameters, doc) = match &found {
        Found::Member(member) if member.name == call.name => {
            let built_in = member.defined.is_none()
                && !matches!(member.receiver, Type::Port(_) | Type::Repository(_));

            if built_in {
                let model = Model::new(&state.analysis.program);
                let found =
                    model.built_in_member(&member.receiver, &member.name, Some(&member.ty))?;
                let about = lookup::about_built_in_member(&found, &member.receiver);

                (found.written(), found.parameters, about)
            } else {
                let (header, doc) = lookup::declared_signature(state, &found)?;
                let parameters = parameters_of(&header);
                (header, parameters, doc)
            }
        }
        Found::Reference(reference) if reference.name == call.name => {
            let (header, doc) = lookup::declared_signature(state, &found)?;
            let parameters = parameters_of(&header);
            (header, parameters, doc)
        }
        _ => return None,
    };

    // A name kept from an earlier check may have moved since.
    if written.line != call.line || written.column != call.column {
        return None;
    }

    let doc_is_empty = doc.is_empty();
    let parameters = labelled(&label, &parameters);
    let active = (!parameters.is_empty()).then(|| call.argument.min(parameters.len() as u32 - 1));

    let documentation = Documentation::MarkupContent(MarkupContent {
        kind: MarkupKind::Markdown,
        value: doc,
    });

    let signature = SignatureInformation {
        label,
        documentation: (!doc_is_empty).then_some(documentation),
        parameters: Some(parameters),
        active_parameter: None,
    };

    Some(SignatureHelp {
        signatures: vec![signature],
        active_signature: Some(0),
        active_parameter: active,
    })
}

/// Each parameter in a declaration's signature, as written:
/// `fn send(to: Location, count: Int): Unit` has `to: Location` and `count: Int`.
fn parameters_of(header: &str) -> Vec<String> {
    let Some(open) = header.find('(') else {
        return Vec::new();
    };

    let mut parameters = Vec::new();
    let mut depth = 0;
    let mut current = String::new();

    for c in header[open + 1..].chars() {
        match c {
            '(' | '[' | '<' | '{' => depth += 1,
            ')' if depth == 0 => break,
            ')' | ']' | '>' | '}' => depth -= 1,
            ',' if depth == 0 => {
                parameters.push(std::mem::take(&mut current));
                continue;
            }
            _ => {}
        }

        current.push(c);
    }

    parameters.push(current);

    (parameters.iter())
        .map(|p| p.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|p| !p.is_empty())
        .collect()
}

/// Each parameter, found in order in the label after its `(`, as the
/// offsets an editor highlights it by, counted in UTF-16 units.
fn labelled(label: &str, parameters: &[String]) -> Vec<ParameterInformation> {
    let units = |text: &str| text.encode_utf16().count() as u32;
    let mut from = label.find('(').map_or(0, |open| open + 1);
    let mut found = Vec::new();

    for parameter in parameters {
        let Some(at) = label[from..].find(parameter.as_str()) else {
            break;
        };

        let start = from + at;
        let end = start + parameter.len();

        found.push(ParameterInformation {
            label: ParameterLabel::LabelOffsets([units(&label[..start]), units(&label[..end])]),
            documentation: None,
        });

        from = end;
    }

    found
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The call at the `|` in `text`, with the `|` taken out.
    fn call(text: &str) -> Option<Call> {
        let at = text.find('|').expect("a cursor");
        let before = &text[..at];
        let line = before.matches('\n').count() as u32 + 1;
        let column = before.rsplit('\n').next().unwrap().chars().count() as u32 + 1;
        call_at(&text.replace('|', ""), line, column)
    }

    #[test]
    fn finds_the_call_and_the_argument_being_typed() {
        let found = call("let x = items.fold([], |").unwrap();
        assert_eq!((found.name.as_str(), found.argument), ("fold", 1));
        assert_eq!((found.line, found.column), (1, 15));

        let found = call("items.fold(|").unwrap();
        assert_eq!((found.name.as_str(), found.argument), ("fold", 0));
    }

    #[test]
    fn a_lambdas_brackets_belong_to_the_call_around_them() {
        let found = call("items.fold([], (all, |").unwrap();
        assert_eq!((found.name.as_str(), found.argument), ("fold", 1));

        let found = call("items.fold([], (all, item) -> all + item.parts.map(p -> |)").unwrap();
        assert_eq!((found.name.as_str(), found.argument), ("map", 0));
    }

    #[test]
    fn commas_in_lists_and_strings_and_closed_calls_dont_count() {
        let found = call("send(\"a, b\", [1, 2], max(1, 2), |").unwrap();
        assert_eq!((found.name.as_str(), found.argument), ("send", 3));
    }

    #[test]
    fn nothing_outside_a_call() {
        assert_eq!(call("let x = (1 + |"), None);
        assert_eq!(call("items.fold(0, add)|"), None);
        assert_eq!(call("// items.fold(|"), None);
        assert_eq!(call("\"items.fold(|\""), None);
    }

    #[test]
    fn block_comments_dont_count() {
        let found = call("send(1, /* a, b ( */ 2, /* c\n , */ |").unwrap();
        assert_eq!((found.name.as_str(), found.argument), ("send", 2));

        assert_eq!(call("send(1, /* items.fold(|"), None);
    }

    #[test]
    fn a_call_over_lines() {
        let found = call("items.fold(\n  [],\n  |").unwrap();
        assert_eq!((found.line, found.argument), (1, 1));
    }

    #[test]
    fn leaves_out_the_arguments_and_closes_what_is_around() {
        let text = "a\n  Console.print(items.fold(0, (t, i) -> t +\nb";
        let found = call_at(text, 2, 41).unwrap();
        assert_eq!(found.name, "fold");

        assert_eq!(
            found.without_arguments(text, 2, true),
            "a\n  Console.print(items.fold())\nb"
        );

        assert_eq!(
            found.without_arguments(text, 2, false),
            "a\n  Console.print(items.fold()\nb"
        );
    }

    #[test]
    fn reads_parameters_from_a_signature() {
        assert_eq!(
            parameters_of("fn send(to: Map<String, Int>, count: Int): Unit"),
            ["to: Map<String, Int>", "count: Int"]
        );

        assert_eq!(parameters_of("fn now(): Int"), Vec::<String>::new());
        assert_eq!(
            parameters_of("fn move(\n  from: Room,\n  to: Room\n)"),
            ["from: Room", "to: Room"]
        );
    }

    #[test]
    fn labels_each_parameter_by_where_it_is() {
        let label = "fn fold<A>(start: A, step: (A, Int) -> A): A";
        let parameters = ["start: A".to_string(), "step: (A, Int) -> A".to_string()];
        let found = labelled(label, &parameters);

        let offsets: Vec<_> = (found.iter())
            .map(|p| match p.label {
                ParameterLabel::LabelOffsets(offsets) => offsets,
                ParameterLabel::Simple(_) => panic!("offsets"),
            })
            .collect();

        assert_eq!(offsets, [[11, 19], [21, 40]]);
    }
}
