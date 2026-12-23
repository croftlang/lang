//! Writing out diagnostics as `croft check` prints them: where each one is,
//! its message, and the source line with a caret under the column.

use croft_syntax::Diagnostic;

use crate::{Source, DEFAULT_MANIFEST_SOURCE, DEFAULT_TARGET};

/// What a diagnostic about the `croft.toml` a project without one is
/// given says after its message.
pub fn no_manifest_note() -> String {
    format!("there's no croft.toml, so the program has one `{DEFAULT_TARGET}` target that starts at `main` and fills standard ports with the standard adapters; add a croft.toml to change that")
}

/// A diagnostic as `file:line:column: error: message`, followed by its
/// source line with a `^` under the column. The file is the source the
/// diagnostic's `SourceId` names in `sources`, under that source's name.
pub fn render_diagnostic(sources: &[Source], diagnostic: &Diagnostic) -> String {
    let span = diagnostic.span;

    if span.source == DEFAULT_MANIFEST_SOURCE {
        return format!(
            "error: {}\n  note: {}",
            diagnostic.message,
            no_manifest_note()
        );
    }

    let Some(file) = sources.get(span.source.0 as usize) else {
        return format!("error: {}", diagnostic.message);
    };

    let mut text = format!(
        "{}:{}:{}: error: {}",
        file.name, span.line, span.column, diagnostic.message
    );

    if let Some(line) = file.text.lines().nth(span.line.saturating_sub(1) as usize) {
        let gutter = span.line.to_string();
        let padding = " ".repeat(gutter.len());

        let caret_offset: String = line
            .chars()
            .take(span.column.saturating_sub(1) as usize)
            .map(|c| if c == '\t' { '\t' } else { ' ' })
            .collect();

        text.push_str(&format!(
            "\n{padding} |\n{gutter} | {line}\n{padding} | {caret_offset}^"
        ));
    }

    text
}

/// The line that ends a list of diagnostics: how many there were, such as
/// `1 error found` or `3 errors found`.
pub fn error_summary(count: usize) -> String {
    format!("{count} error{} found", if count == 1 { "" } else { "s" })
}
