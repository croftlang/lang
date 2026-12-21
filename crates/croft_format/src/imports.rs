//! Putting a file's first run of imports in order.
//!
//! Imports written on one line come first, shortest to longest. Imports
//! written over several lines come after them, shortest to longest too,
//! each with a blank line above it, and a blank line separates the imports
//! from the code below. Imports the same length keep the order they were
//! written in. A comment directly above an import moves with it, except
//! above the first, where it may be about the whole file.
//!
//! This works on text the formatter has already laid out, so every import
//! at the top level starts its line with `import`, and one written over
//! several lines ends with a line starting with `}`.

/// One import with the comments directly above it.
struct Import<'a> {
    /// The comment lines directly above the import, with no blank line
    /// between them and it.
    comments: Vec<&'a str>,
    /// The lines of the import itself.
    lines: Vec<&'a str>,
}

impl Import<'_> {
    /// Whether the import is written over several lines.
    fn is_block(&self) -> bool {
        self.lines.len() > 1
    }

    /// How long the import is, in characters, counting every line of it.
    fn length(&self) -> usize {
        self.lines.iter().map(|line| line.chars().count()).sum()
    }
}

/// `formatted` with its first run of imports put in order, or `None` when
/// it has no imports, or when the run holds something the order could
/// move wrongly, such as a `/* */` comment.
pub(crate) fn order_imports(formatted: &str) -> Option<String> {
    let lines: Vec<&str> = formatted.lines().collect();
    // Comments above the first import stay where they are, since they may
    // be about the whole file.
    let start = lines.iter().position(|line| starts_import(line))?;

    let mut imports: Vec<Import> = Vec::new();
    let mut comments: Vec<&str> = Vec::new();
    let mut at = start;
    let mut end = start;

    while at < lines.len() {
        let line = lines[at];

        if line.trim().is_empty() {
            // A comment with a blank line below it belongs to no import,
            // and there's no telling where it should go.
            if !comments.is_empty() {
                return None;
            }

            at += 1;
            continue;
        }

        if is_line_comment(line) {
            comments.push(line);
            at += 1;
            continue;
        }

        if !starts_import(line) {
            break;
        }

        let mut import_lines = vec![line];
        at += 1;

        if opens_a_block(line) {
            loop {
                let next = *lines.get(at)?;

                if next.trim_start().starts_with("/*") {
                    return None;
                }

                import_lines.push(next);
                at += 1;

                if next.starts_with('}') {
                    break;
                }
            }
        }

        imports.push(Import {
            comments: std::mem::take(&mut comments),
            lines: import_lines,
        });
        end = at;
    }

    // A block comment anywhere in the run could hold a line that looks
    // like an import, so the run is left as it was.
    if (lines[start..end].iter()).any(|line| line.trim_start().starts_with("/*")) {
        return None;
    }

    let (mut blocks, mut single): (Vec<Import>, Vec<Import>) =
        imports.into_iter().partition(Import::is_block);

    single.sort_by_key(Import::length);
    blocks.sort_by_key(Import::length);

    let mut ordered: Vec<String> = lines[..start].iter().map(|line| line.to_string()).collect();

    for import in &single {
        push_import(&mut ordered, import);
    }

    for import in &blocks {
        if ordered.last().is_some_and(|line| !line.is_empty()) {
            ordered.push(String::new());
        }

        push_import(&mut ordered, import);
    }

    let rest: Vec<&str> = (lines[end..].iter().copied())
        .skip_while(|line| line.trim().is_empty())
        .collect();

    if !rest.is_empty() {
        ordered.push(String::new());
        ordered.extend(rest.iter().map(|line| line.to_string()));
    }

    let mut text = ordered.join("\n");
    text.push('\n');

    Some(text)
}

/// Adds an import's comments and lines to `ordered`.
fn push_import(ordered: &mut Vec<String>, import: &Import) {
    ordered.extend(import.comments.iter().map(|line| line.to_string()));
    ordered.extend(import.lines.iter().map(|line| line.to_string()));
}

/// Whether the line starts an import at the top level.
fn starts_import(line: &str) -> bool {
    line.starts_with("import ") || line.starts_with("import{")
}

/// Whether an import's first line leaves its braces open, so the import
/// goes on over the lines below.
fn opens_a_block(line: &str) -> bool {
    line.contains('{') && !line.contains('}')
}

/// Whether the line is a `//` comment at the top level.
fn is_line_comment(line: &str) -> bool {
    line.starts_with("//")
}
