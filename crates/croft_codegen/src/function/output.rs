//! Writing lines with indentation, and the finished function.

use super::unused::{is_write_to, mentions, tidy_condition, unchecked_lines};
use super::Writer;

impl<'g, 'a> Writer<'g, 'a> {
    /// Writes one line at the current indentation.
    pub fn line(&mut self, text: impl AsRef<str>) {
        let text = tidy_condition(text.as_ref());
        self.lines
            .push(format!("{}{text}", "    ".repeat(self.depth)));
    }

    /// Writes `header {` and indents what follows until `close`.
    pub fn open(&mut self, header: impl AsRef<str>) {
        self.line(format!("{} {{", header.as_ref()));
        self.depth += 1;
    }

    /// A preprocessor line, such as `#ifdef CROFT_CHECKS`, at the start of the line.
    pub fn directive(&mut self, text: &str) {
        self.lines.push(text.to_string());
    }

    /// Writes `}` and ends the indentation `open` began.
    pub fn close(&mut self) {
        self.depth -= 1;
        self.line("}");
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

        // A parameter only used in checked lines is still unused otherwise.
        let unchecked: Vec<&String> = unchecked_lines(&self.lines);

        for parameter in &self.parameters {
            if !unchecked.iter().any(|line| mentions(line, parameter)) {
                out.push_str(&format!("    (void) {parameter};\n"));
            }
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

        // A variable a build without checks only writes to, such as a value built
        // just to be checked when checks are on, is marked as used.
        for declaration in &declarations {
            let name = declared_name(declaration);

            if unchecked
                .iter()
                .all(|line| !mentions(line, name) || is_write_to(line, name))
            {
                out.push_str(&format!("    (void) {name};\n"));
            }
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
        .rsplit(' ')
        .next()
        .unwrap_or_default()
}
