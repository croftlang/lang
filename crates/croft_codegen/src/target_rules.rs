//! The rules a program has to keep to be built for a target, beyond the
//! ones `croft check` applies to every program. They depend on what the
//! target sets in `croft.toml`, such as `debug = false`, or on the C
//! compiler it names with `cc`.
//!
//! The rules here read only the checked program, so they cost next to
//! nothing. The rule that needs the program's C, the stack budget, is in
//! the command-line tool, which runs both (`croft_cli/src/targets.rs`).

use croft_analysis::{Program, TargetConfig};
use croft_syntax::Span;

/// A rule a program breaks on one target: what's wrong, naming the
/// target, and the place in the source it's about, when it's one place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetError {
    pub message: String,
    pub span: Option<Span>,
}

impl TargetError {
    /// The message as `croft compile`, `croft run` and `croft size` print
    /// it: after the file, line and column, when it has a place.
    pub fn located(&self, program: &Program) -> String {
        match self.span {
            Some(span) => format!(
                "{}: {}",
                crate::names::source_place(program, span),
                self.message
            ),
            None => self.message.clone(),
        }
    }
}

/// Every rule `target` sets that reads only the checked program, in the
/// order they're reported. Writing C for the target fails on the first
/// (`Generator::new`), and `croft check` reports them all.
pub fn program_rules(program: &Program, target: &TargetConfig) -> Vec<TargetError> {
    let name = &target.name.name;
    let mut errors = Vec::new();

    if !target.debug {
        errors.extend(no_debug(program, name));
    }

    // A rule that depends on the target's C compiler goes here too, read
    // from `croft_analysis::manifest::compiler_layout(target.cc.as_deref())`,
    // such as a whole number z88dk's `Float` can't hold exactly.

    errors
}

/// The first call to `debug` or `debug_stop` in a program built for a
/// target that sets `debug = false`.
fn no_debug(program: &Program, target: &str) -> Option<TargetError> {
    let first = (program.facts.builtins.iter())
        .filter(|builtin| builtin.name == "debug" || builtin.name == "debug_stop")
        .min_by_key(|builtin| {
            (
                builtin.span.source.0,
                builtin.span.line,
                builtin.span.column,
            )
        })?;

    Some(TargetError {
        message: format!(
            "`{}` is turned off for target `{target}`: take it out, or remove `debug = false` from `[target.{target}]`",
            first.name
        ),
        span: Some(first.span),
    })
}
