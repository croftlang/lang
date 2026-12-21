//! The rules a program keeps on each target in `croft.toml`, beyond the
//! ones every program keeps. `croft check` and the editor apply them for
//! every target, and `croft compile`, `croft run` and `croft size` for the
//! one they build, all through `check_target`.
//!
//! Most read only the checked program (`croft_codegen::program_rules`).
//! The stack budget needs the program's C, which is written in memory and
//! never saved or compiled here.

use std::thread;

use croft_analysis::{Program, TargetConfig, DEFAULT_MANIFEST_SOURCE};
use croft_codegen::{GeneratedFile, SizeReport, TargetError};
use croft_syntax::{Diagnostic, Span};

use crate::stack::{self, StackLimit};

/// The stack each target's thread gets: 8 MiB, what the main thread has
/// on Linux and macOS.
const THREAD_STACK: usize = 8 << 20;

/// Which of a target's rules to apply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rules {
    /// Only those that read the checked program, which cost next to
    /// nothing, for the editor as you type.
    WithoutC,
    /// Every rule, the stack budget too, which needs the program's C.
    All,
}

/// What applying a target's rules found.
pub struct Checked {
    /// The target's C and the size report on it, made in memory, when
    /// `Rules::All` was asked for and the rules that read the program pass.
    pub generated: Option<(Vec<GeneratedFile>, SizeReport)>,
    /// Each rule the program breaks on the target, each naming it.
    pub errors: Vec<TargetError>,
}

impl Checked {
    /// What applying the rules found when the target's C can't be made.
    fn failed(message: String) -> Checked {
        Checked {
            generated: None,
            errors: vec![TargetError {
                message,
                span: None,
            }],
        }
    }
}

/// Applies the rules `target` sets to a checked program. The C is written
/// only for `Rules::All`, and only when the rules that read the program
/// pass, since it can't be written otherwise. A target `croft.toml`
/// doesn't have is an error listing the ones it does.
pub fn check_target(program: &Program, target: &str, rules: Rules) -> Checked {
    let Some(manifest) = &program.manifest else {
        return Checked::failed(
            "the program has no croft.toml, so there is nothing to compile".to_string(),
        );
    };

    let config = match manifest.find_target(target) {
        Ok(config) => config,
        Err(message) => return Checked::failed(message),
    };

    // A target that sets constants of its own builds the program checked
    // again with them.
    let program = match target_program(program, target) {
        Ok(program) => program,
        Err(errors) => {
            return Checked {
                generated: None,
                errors,
            }
        }
    };

    let program = program.program();
    let errors = croft_codegen::program_rules(program, config);

    if !errors.is_empty() || rules == Rules::WithoutC {
        return Checked {
            generated: None,
            errors,
        };
    }

    let (files, report) = match croft_codegen::generate_with_report(program, target) {
        Ok(generated) => generated,
        Err(errors) => {
            return Checked {
                generated: None,
                errors,
            }
        }
    };

    // A copy of a value over 64 KiB is an error at the line asking for it.
    let mut errors = report.large_copies.clone();

    if let Err(message) = stack::fits(&report.stack, StackLimit::of(Some(config)), target) {
        errors.push(TargetError {
            message,
            span: None,
        });
    }

    Checked {
        generated: Some((files, report)),
        errors,
    }
}

/// The program a target builds: the one checked, or the one checked again
/// with the constants the target sets.
pub enum ForTarget<'p> {
    Same(&'p Program),
    Checked(Box<Program>),
}

impl ForTarget<'_> {
    /// The program the target builds.
    pub fn program(&self) -> &Program {
        match self {
            ForTarget::Same(program) => program,
            ForTarget::Checked(program) => program,
        }
    }
}

/// The program as `target` builds it: checked again with the constants the
/// target sets in `[target.<name>.constants]`, or `program` itself when it
/// sets none. Fails with each mistake that only shows on the target.
pub fn target_program<'p>(
    program: &'p Program,
    target: &str,
) -> Result<ForTarget<'p>, Vec<TargetError>> {
    match croft_analysis::check_for_target(program, target) {
        None => Ok(ForTarget::Same(program)),
        Some(Ok(checked)) => Ok(ForTarget::Checked(Box::new(checked))),
        Some(Err(errors)) => Err((errors.into_iter())
            .map(|error| TargetError {
                message: error.message,
                span: Some(error.span),
            })
            .collect()),
    }
}

/// The rules each target in `croft.toml` sets that the program breaks, or
/// only `only`'s, as diagnostics in the order `croft.toml` lists the
/// targets. Each target is checked on a thread of its own. A rule about
/// one place in the source is reported there; one about the whole program,
/// such as the stack, at the target's name in `croft.toml`, or at the
/// first context when there's no croft.toml. A target with no `main`, and
/// no `fn main()` in the root module, has nothing to run, so only the rules
/// that read the program are applied to it: checking doesn't need a `main`,
/// and building says to add one.
pub fn diagnostics(program: &Program, only: Option<&str>, rules: Rules) -> Vec<Diagnostic> {
    let Some(manifest) = &program.manifest else {
        return Vec::new();
    };

    // In the order croft.toml lists them, which `targets` doesn't keep.
    let mut targets: Vec<&TargetConfig> = (manifest.targets.iter())
        .filter(|target| only.is_none_or(|only| target.name.name == only))
        .collect();

    targets.sort_by_key(|target| (target.name.span.line, target.name.span.column));

    let checked: Vec<(&TargetConfig, Vec<TargetError>)> = thread::scope(|scope| {
        let running: Vec<_> = (targets.into_iter())
            .map(|target| {
                let name = target.name.name.as_str();

                let rules = match starts(program, target) {
                    true => rules,
                    false => Rules::WithoutC,
                };

                // As much stack as the main thread has, so code nested as
                // deep as the parser allows is written as it is there.
                let thread = thread::Builder::new()
                    .stack_size(THREAD_STACK)
                    .spawn_scoped(scope, move || check_target(program, name, rules).errors);

                (target, thread)
            })
            .collect();

        // A panic in writing the C mustn't stop the editor's server.
        (running.into_iter())
            .map(|(target, thread)| {
                let errors = thread.ok().and_then(|thread| thread.join().ok());

                (target, errors.unwrap_or_default())
            })
            .collect()
    });

    let mut diagnostics: Vec<Diagnostic> = Vec::new();

    let found = (checked.into_iter()).flat_map(|(target, errors)| {
        (errors.into_iter()).map(move |error| Diagnostic {
            span: (error.span).unwrap_or_else(|| whole_program(program, target)),
            message: error.message,
        })
    });

    // A mistake that's the same on every target, such as a value built up
    // with no `Length`, is reported once.
    for diagnostic in found {
        if !diagnostics.contains(&diagnostic) {
            diagnostics.push(diagnostic);
        }
    }

    diagnostics
}

/// Whether `target` has somewhere to start: its `main`, or else a `fn
/// main()` in the root module.
fn starts(program: &Program, target: &TargetConfig) -> bool {
    if target.main.is_some() {
        return true;
    }

    let root = croft_analysis::packages::root_module(program.manifest.as_ref());

    (program.contexts.get(&root))
        .is_some_and(|module| module.functions.iter().any(|f| f.name.name == "main"))
}

/// Where a rule about the whole program on `target` is reported: the
/// target's name in `croft.toml`, or the name of the first context when the
/// target is the one a project without croft.toml gets.
fn whole_program(program: &Program, target: &TargetConfig) -> Span {
    let span = target.name.span;

    if span.source != DEFAULT_MANIFEST_SOURCE {
        return span;
    }

    program.first_context().unwrap_or(span)
}
