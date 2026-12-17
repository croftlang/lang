//! Printing diagnostics with the offending source line.

use croft_analysis::{error_summary, render_diagnostic, Source};
use croft_syntax::Diagnostic;

use crate::project::Project;

/// Prints each diagnostic, then how many there were.
pub fn print_diagnostics(project: &Project, diagnostics: &[Diagnostic]) {
    // Diagnostics name each file by the path it was read from.
    let sources: Vec<Source> = (project.files.iter())
        .map(|file| Source {
            name: file.path.display().to_string(),
            text: file.text.clone(),
            package: file.package.clone(),
            uses_packages: Some(file.uses_packages.clone()),
        })
        .collect();

    for diagnostic in diagnostics {
        eprintln!("{}", render_diagnostic(&sources, diagnostic));
    }

    eprintln!("\n{}", error_summary(diagnostics.len()));
}
