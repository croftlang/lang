//! Colour and weight for text printed to a terminal. Text stays plain when
//! standard output isn't a terminal, such as a pipe or a file, or when the
//! `NO_COLOR` environment variable is set (https://no-color.org).

use std::io::IsTerminal;

/// Whether to add terminal styles to printed text.
#[derive(Debug, Clone, Copy)]
pub struct Style {
    enabled: bool,
}

impl Style {
    /// Styles for standard output: on for a terminal unless `NO_COLOR` is set
    /// to something.
    pub fn for_stdout() -> Style {
        let no_color = std::env::var_os("NO_COLOR").is_some_and(|value| !value.is_empty());

        Style {
            enabled: std::io::stdout().is_terminal() && !no_color,
        }
    }

    /// No styles at all, for tests and for text that isn't printed.
    #[cfg(test)]
    pub fn plain() -> Style {
        Style { enabled: false }
    }

    /// `text` in bold.
    pub fn bold(self, text: &str) -> String {
        self.wrap("1", text)
    }

    /// `text` faint, for notes beside the main output.
    pub fn dim(self, text: &str) -> String {
        self.wrap("2", text)
    }

    /// `text` in bold cyan, for the name the output is about.
    pub fn name(self, text: &str) -> String {
        self.wrap("1;36", text)
    }

    /// `text` between the escape code for `code` and a reset, or as it is
    /// when styles are off.
    fn wrap(self, code: &str, text: &str) -> String {
        if !self.enabled || text.is_empty() {
            return text.to_string();
        }

        format!("\x1b[{code}m{text}\x1b[0m")
    }
}
