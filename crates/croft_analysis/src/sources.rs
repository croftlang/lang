//! Checking a program held in memory: its source files and its `croft.toml`,
//! each a name and a text, so a caller without a file system can check one.

use croft_syntax::ast::FileLocation;
use croft_syntax::{parse, Diagnostic, SourceId};

use crate::{analyze_target, check, Manifest, Program, MANIFEST_FILE};

/// A file of a program, and its text.
#[derive(Debug, Clone)]
pub struct Source {
    /// Its name, such as `main.croft` or `engine/parser.croft`. A source
    /// called `croft.toml` is the program's project file.
    pub name: String,
    /// What the file holds.
    pub text: String,
    /// The prefix of the package the file is part of, such as `Money`, or
    /// `None` for the program's own files.
    pub package: Option<String>,
    /// The prefixes of the packages the file may use, from its package's
    /// `[dependencies]`, or the program's. `None` lets it use any.
    pub uses_packages: Option<Vec<String>>,
}

/// Parses and checks `sources` as one program. Each source's `SourceId` is
/// its place in the list, so diagnostics point back into it. The source
/// called `croft.toml`, which comes last by convention, is read as the
/// project file; without one, the program is given the default
/// (`Manifest::default_for`), named `fallback_name`.
/// The program's `sources` are the sources' names. Each file's path is its
/// source's name, for the paths written in it, and no file it names is
/// looked for, since the sources needn't be on a disk: a caller that
/// reads them from one sets `locations` with their folders.
pub fn check_sources(sources: &[Source], fallback_name: &str) -> Result<Program, Vec<Diagnostic>> {
    check_sources_at(sources, fallback_name, &[])
}

/// `check_sources`, with where each source is, by its place in `sources`:
/// its path inside its program's or package's folder, and that folder on
/// this machine. A source with none is where its name says, with no
/// folder. The program checks that each file an adapter names is there.
pub fn check_sources_at(
    sources: &[Source],
    fallback_name: &str,
    locations: &[Option<FileLocation>],
) -> Result<Program, Vec<Diagnostic>> {
    let mut modules = Vec::new();
    let mut errors = Vec::new();
    let mut manifest = None;

    for (index, file) in sources.iter().enumerate() {
        let source = SourceId(index as u32);

        if file.name == MANIFEST_FILE {
            match Manifest::parse(&file.text, source) {
                Ok(parsed) => manifest = Some(parsed),
                Err(error) => errors.push(error),
            }

            continue;
        }

        match parse(&file.text, source) {
            Ok(mut module) => {
                module.package = file.package.clone();
                module.uses_packages = file.uses_packages.clone();
                module.location = match locations.get(index).cloned().flatten() {
                    Some(location) => Some(location),
                    None => Some(FileLocation {
                        path: file.name.clone(),
                        folder: None,
                    }),
                };
                modules.push(module);
            }
            Err(error) => errors.push(error),
        }
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    let manifest = manifest.unwrap_or_else(|| Manifest::default_for(fallback_name));

    let mut program = check(modules, Some(manifest))?;

    program.sources = sources.iter().map(|file| file.name.clone()).collect();

    Ok(program)
}

/// The program as `target` builds it, checked again with the constants the
/// target sets in `[target.<name>.constants]`, or `None` when it sets none
/// and the program is built as checked. A target that sets none is checked
/// again too when checking with the code's values left a check to each
/// target, since the code's values are its own. A mistake that only shows on the
/// target says so, "on target `spectrum_48k`, ...", unless it's reported
/// in croft.toml, where its message already names the target.
pub fn check_for_target(
    program: &Program,
    target: &str,
) -> Option<Result<Program, Vec<Diagnostic>>> {
    let manifest = program.manifest.as_ref()?;
    let config = manifest.target(target)?;

    // A target that sets no constants uses the code's values, which were
    // checked already, unless a check was left to each target.
    if config.constants.is_empty() && !program.facts.left_for_targets {
        return None;
    }

    let in_manifest = config.name.span.source;
    let analysis = analyze_target(program.parsed.clone(), Some(manifest.clone()), target);

    // Its program is the one checked, which has the code's values.
    if config.constants.is_empty() && analysis.diagnostics.is_empty() {
        return None;
    }

    if analysis.diagnostics.is_empty() {
        let mut checked = analysis.program;
        checked.sources = program.sources.clone();

        return Some(Ok(checked));
    }

    let errors = (analysis.diagnostics.into_iter())
        .map(|mut error| {
            if error.span.source != in_manifest {
                error.message = format!("on target `{target}`, {}", error.message);
            }

            error
        })
        .collect();

    Some(Err(errors))
}
