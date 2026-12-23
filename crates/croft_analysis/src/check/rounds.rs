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
    analyze_for(files, manifest, None)
}

/// Checks the program like `analyze`, as `target` builds it: each constant
/// the target sets in `[target.<name>.constants]` has the target's value in
/// place of the one in the code, so constants worked out from it, and every
/// check that reads them, follow the target. A name there that isn't a
/// constant the target can set is an error.
pub fn analyze_target(files: Vec<File>, manifest: Option<Manifest>, target: &str) -> Analysis {
    analyze_for(files, manifest, Some(target))
}

/// `analyze`, for `target` when there is one. The program keeps the files
/// as they were given, so it can be checked again for another target.
fn analyze_for(files: Vec<File>, manifest: Option<Manifest>, target: Option<&str>) -> Analysis {
    let mut analysis = analyze_rounds(files.clone(), manifest, target);
    analysis.program.parsed = files;

    analysis
}

/// Checks the program in rounds, for `analyze_for`.
fn analyze_rounds(files: Vec<File>, manifest: Option<Manifest>, target: Option<&str>) -> Analysis {
    let mut files = files;

    let targets = manifest.iter().flat_map(|m| &m.targets);
    let bound: Vec<String> = targets.clone().flat_map(|t| t.named_modules()).collect();

    // The standard adapters that may fill a standard port by default on
    // some target, loaded when the program loads the port's module. A
    // program with no croft.toml is built for this machine.
    let mut defaults: Vec<&'static str> = Vec::new();
    let machines = targets.map(|target| target.standard_machine());

    let machines: Vec<croft_std::Machine> = match manifest {
        Some(_) => machines.collect(),
        None => vec![croft_std::Machine::Host],
    };

    for machine in machines {
        for module in machine.default_adapters() {
            if !defaults.contains(module) {
                defaults.push(module);
            }
        }
    }

    let root = crate::packages::root_module(manifest.as_ref());
    crate::packages::name_root_modules(&mut files, &root);

    let mut package_errors = crate::packages::add_package_contexts(&mut files, &bound);
    package_errors.extend(super::standard_aliases::use_standard_names(&mut files));
    crate::standard::add_standard_sources(&mut files, &bound, &defaults);
    super::constraint_names::order_constraint_arguments(&mut files, &manifest);

    let mut made: Vec<Request> = Vec::new();

    loop {
        let (mut analysis, requests) = check_round(files.clone(), manifest.clone(), &made, target);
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
    target: Option<&str>,
) -> (Analysis, Vec<Request>) {
    let mut program = Program::from_files(files);
    program.instances = made.to_vec();

    for (name, context) in &mut program.contexts {
        context.is_standard = crate::standard::standard_source(name).is_some();
    }

    program.manifest = manifest;

    let mut errors = Vec::new();

    let target_constants = match target {
        Some(target) => {
            let (set, mut wrong) = super::target_constants::apply(&mut program, target);
            errors.append(&mut wrong);

            set
        }
        None => HashMap::new(),
    };

    let tables = program
        .contexts
        .iter()
        .map(|(name, context)| (name.clone(), build_table(context, &mut errors)))
        .collect();

    let mut checker = Checker::new(&program, tables, errors);
    checker.target = target.map(str::to_string);
    checker.target_constants = target_constants;

    // With the values in the code, checks that read a constant a target
    // sets are left to each target.
    if target.is_none() {
        checker.set_by_targets = super::target_constants::set_by_targets(&program);
    }

    for context in program.contexts.values() {
        checker.check_context(context);
    }

    checker.check_type_cycles();

    // Bodies are checked even when a declaration or `croft.toml` is wrong,
    // so every mistake shows at once and editors know what each name is. A
    // type that can't be found is unknown, and nothing unknown is reported
    // again, so one mistake doesn't bring others with it.
    for context in program.contexts.values() {
        checker.check_bodies(context);
    }

    checker.check_instance_lengths();

    checker.check_adapter_c();

    if let Some(manifest) = &program.manifest {
        checker.check_manifest(manifest);
    }

    checker.check_cycles();
    checker.check_recursion();
    checker.check_tasks();
    checker.check_effects();

    for (message, span) in checker.faults.get_mut().unreported() {
        checker.error(message, span);
    }

    let left_for_targets = checker.left_for_targets.get();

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

    facts.left_for_targets = left_for_targets;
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
