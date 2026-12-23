//! Writing lines with indentation, and the finished function.

use super::unused::{is_write_to, mentions, tidy_condition};
use super::Writer;

impl<'g, 'a> Writer<'g, 'a> {
    /// Writes one line at the current indentation, unless it comes after a
    /// `loop` that never ends, where it can't run.
    pub fn line(&mut self, text: impl AsRef<str>) {
        if self.ended_at.is_some() {
            return;
        }

        let text = tidy_condition(text.as_ref());
        self.lines
            .push(format!("{}{text}", "    ".repeat(self.depth)));
    }

    /// Writes `header {` and indents what follows until `close`.
    pub fn open(&mut self, header: impl AsRef<str>) {
        self.line(format!("{} {{", header.as_ref()));
        self.depth += 1;
    }

    /// Writes `}` and ends the indentation `open` began. Code after the
    /// block can run again once the block a `loop` that never ends was in
    /// closes, since something in it may have skipped the loop.
    pub fn close(&mut self) {
        self.depth -= 1;

        if self.ended_at.is_some_and(|at| self.depth < at) {
            self.ended_at = None;
        }

        self.line("}");
    }

    /// Notes that what's just been written is a `loop` that never ends, so
    /// nothing after it in the block it's in is written.
    pub fn never_carry_on(&mut self) {
        self.ended_at = Some(self.depth);
    }

    /// How many lines are written so far, for `take_since`.
    pub fn mark(&self) -> usize {
        self.lines.len()
    }

    /// Writes `text` in place of the line at `mark`, at that line's depth:
    /// a value's first step, once what follows has decided where it goes.
    pub fn restart(&mut self, mark: usize, text: impl AsRef<str>) {
        let Some(line) = self.lines.get_mut(mark) else {
            return;
        };

        let indent = line.len() - line.trim_start().len();
        *line = format!("{}{}", " ".repeat(indent), tidy_condition(text.as_ref()));
    }

    /// Lines written since `mark`, taken out so they can be placed elsewhere.
    pub fn take_since(&mut self, mark: usize) -> Vec<String> {
        self.lines.split_off(mark)
    }

    /// Writes lines taken out by `take_since` back, one level further in.
    pub fn put_back(&mut self, lines: Vec<String>) {
        for line in lines {
            self.lines.push(format!("    {line}"));
        }
    }

    /// The finished function: its signature, declarations, then statements.
    pub fn finish(self, signature: &str) -> String {
        let mut out = format!("{signature}\n{{\n");

        let used = |declaration: &&String| {
            let name = declared_name(declaration);
            self.lines.iter().any(|line| mentions(line, name))
        };

        let declarations: Vec<&String> = self.declarations.iter().filter(used).collect();

        for declaration in &declarations {
            out.push_str(declaration);
            out.push('\n');
        }

        if !declarations.is_empty() && !self.lines.is_empty() {
            out.push('\n');
        }

        for declaration in &declarations {
            let name = declared_name(declaration);

            if self.cleared_first.iter().any(|cleared| cleared == name) {
                out.push_str(&format!("    croft_clear(&{name}, sizeof ({name}));\n"));
            }
        }

        for parameter in &self.parameters {
            if !self.lines.iter().any(|line| mentions(line, parameter)) {
                out.push_str(&format!("    (void) {parameter};\n"));
            }
        }

        // A function that ends in a `loop` that never ends never gives back
        // its result.
        let never_gives_back = self.ended_at.is_some()
            && mentions(signature, "out")
            && !self.lines.iter().any(|line| mentions(line, "out"));

        if never_gives_back {
            out.push_str("    (void) out;\n");
        }

        // A variable that's only written to is marked as used: after the
        // rest, unless the function ends in a `loop` that never ends, when
        // nothing after it could run.
        let only_written: Vec<&str> = (declarations.iter())
            .map(|declaration| declared_name(declaration))
            .filter(|name| {
                (self.lines.iter()).all(|line| !mentions(line, name) || is_write_to(line, name))
            })
            .collect();

        let marked: Vec<String> = (only_written.iter())
            .map(|name| format!("    (void) {name};\n"))
            .collect();

        if self.ended_at.is_some() {
            out.extend(marked.iter().map(String::as_str));
        }

        for line in &self.lines {
            if [
                super::task::PAUSE,
                super::task::MAY_WAIT,
                super::task::WAITED,
            ]
            .contains(&line.trim())
                || super::task::is_step_call(line)
            {
                continue;
            }

            out.push_str(line);
            out.push('\n');
        }

        if self.ended_at.is_none() {
            out.extend(marked.iter().map(String::as_str));
        }

        out.push_str("}\n\n");

        out
    }
}

/// The name a declaration such as `croft_int total;` or
/// `croft_length order[16];` declares.
pub(super) fn declared_name(declaration: &str) -> &str {
    let before_length = declaration.split('[').next().unwrap_or_default();

    before_length
        .trim_end_matches(';')
        .rsplit([' ', '*'])
        .next()
        .unwrap_or_default()
}
