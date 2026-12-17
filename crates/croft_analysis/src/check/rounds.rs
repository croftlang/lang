//! Checking a program in rounds, each adding the generic instances the one
//! before asked for, until a round asks for none that are new.

use std::collections::HashMap;

use croft_syntax::ast::File;
use croft_syntax::{Diagnostic, SourceId};

use super::Checker;
use crate::generics::{instance_file, Request, MAX_GROWTH};
use crate::manifest::Manifest;
use crate::program::Program;
use crate::symbols::{build_table, SymbolTable};

/// Merges the files into one program and checks it, with the project file if there is one.
pub fn check(files: Vec<File>, manifest: Option<Manifest>) -> Result<Program, Vec<Diagnostic>> {
    let analysis = analyze(files, manifest);

    if analysis.diagnostics.is_empty() {
        Ok(analysis.program)
    } else {
        Err(analysis.diagnostics)
    }
}

/// What checking found, kept even when there are errors, for editors: the
/// program with what was learned about it, the errors, and each context's names.
pub struct Analysis {
    pub program: Program,
    pub diagnostics: Vec<Diagnostic>,
    pub symbols: HashMap<String, SymbolTable>,
}

/// Checks the program like `check`, but keeps everything checking learned.
/// Generic templates are checked through their instances, which are made in
/// rounds: each round checks the program with the instances made so far, and
/// the next adds those it asked for, until none are new. A type nested by
/// hand asks for all its instances in one round, however deep it is. Rounds
/// stop early only when instances keep asking for bigger ones of their own
/// kind, which would never end.
pub fn analyze(files: Vec<File>, manifest: Option<Manifest>) -> Analysis {
    let mut files = files;

    let bound: Vec<String> = (manifest.iter().flat_map(|m| &m.targets))
        .flat_map(|t| &t.adapters)
        .map(|(_, adapter)| adapter.name.clone())
        .collect();

    let package_errors = crate::packages::add_package_contexts(&mut files, &bound);
    crate::standard::add_standard_sources(&mut files, &bound);
    super::constraint_names::order_constraint_arguments(&mut files, &manifest);

    let mut made: Vec<Request> = Vec::new();

    loop {
        let (mut analysis, requests) = check_round(files.clone(), manifest.clone(), &made);
        analysis
            .diagnostics
            .splice(0..0, package_errors.iter().cloned());
        let new: Vec<Request> = requests.into_iter().filter(|r| !made.contains(r)).collect();

        if new.is_empty() {
            return analysis;
        }

        if let Some(endless) = new.iter().find(|request| request.growth > MAX_GROWTH) {
            analysis.diagnostics = vec![without_end(endless)];

            return analysis;
        }

        for request in new {
            let source = SourceId(INSTANCE_SOURCES - made.len() as u32);

            if let Some(file) = instance_file(&request, &files, source) {
                files.push(file);
            }

            made.push(request);
        }
    }
}

/// The error for instances that keep asking for bigger ones, such as
/// `request`, placed at the use that asked for it, inside the template that
/// keeps asking: its type arguments are placed there.
fn without_end(request: &Request) -> Diagnostic {
    let message = format!(
        "generic types and functions ask for instances without end, such as `{}`",
        request.name()
    );

    let span = (request.arguments.iter())
        .map(|argument| argument.path.span())
        .find(|span| span.line != 0)
        .unwrap_or_default();

    Diagnostic::new(message, span)
}

/// Instances get source ids counting down from here, below the standard contexts'.
const INSTANCE_SOURCES: u32 = u32::MAX - 64;

/// One round of checking, with the instances `made` so far, and the
/// instances it asked for.
fn check_round(
    files: Vec<File>,
    manifest: Option<Manifest>,
    made: &[Request],
) -> (Analysis, Vec<Request>) {
    let mut program = Program::from_files(files);
    program.instances = made.to_vec();

    for (name, context) in &mut program.contexts {
        context.is_standard = crate::standard::standard_source(name).is_some();
    }

    program.manifest = manifest;

    let mut errors = Vec::new();

    let tables = program
        .contexts
        .iter()
        .map(|(name, context)| (name.clone(), build_table(context, &mut errors)))
        .collect();

    let mut checker = Checker::new(&program, tables, errors);

    for context in program.contexts.values() {
        checker.check_context(context);
    }

    checker.check_type_cycles();

    checker.check_domain();

    if let Some(manifest) = &program.manifest {
        checker.check_manifest(manifest);
    }

    // Bodies are checked even when a declaration or `croft.toml` is wrong,
    // so every mistake shows at once and editors know what each name is. A
    // type that can't be found is unknown, and nothing unknown is reported
    // again, so one mistake doesn't bring others with it.
    for context in program.contexts.values() {
        checker.check_bodies(context);
    }

    checker.check_cycles();
    checker.check_recursion();
    checker.check_tasks();

    for (message, span) in checker.faults.get_mut().unreported() {
        checker.error(message, span);
    }

    let Checker {
        errors,
        mut facts,
        requests,
        references,
        contexts,
        tables,
        ..
    } = checker;

    let mut seen = std::collections::HashSet::new();
    let mut references = references.into_inner();
    references
        .retain(|r| seen.insert((r.span.source.0, r.span.line, r.span.column, r.name.clone())));
    facts.references = references;

    let mut seen = std::collections::HashSet::new();
    let mut contexts = contexts.into_inner();
    contexts.retain(|c| seen.insert((c.span.source.0, c.span.line, c.span.column)));
    facts.contexts = contexts;

    let mut seen = std::collections::HashSet::new();
    (facts.members)
        .retain(|m| seen.insert((m.span.source.0, m.span.line, m.span.column, m.name.clone())));

    let mut seen = std::collections::HashSet::new();
    (facts.builtins).retain(|b| seen.insert((b.span.source.0, b.span.line, b.span.column)));

    let mut seen = std::collections::HashSet::new();
    (facts.formats).retain(|f| seen.insert((f.span.source.0, f.span.line, f.span.column)));

    program.facts = facts;

    let mut diagnostics = errors;
    diagnostics.sort_by_key(|error| (error.span.source.0, error.span.line, error.span.column));

    let analysis = Analysis {
        program,
        diagnostics,
        symbols: tables,
    };

    (analysis, requests.into_inner())
}
