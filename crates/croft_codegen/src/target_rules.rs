//! The rules a program has to keep to be built for a target, beyond the
//! ones `croft check` applies to every program. They depend on what the
//! target sets in `croft.toml`, such as `debug = false` or `max_length`, or
//! on the C compiler it names with `cc`, such as z88dk's `Float`, which
//! can't hold every whole number exactly.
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
/// order they're reported, and each value built up with no `Length`.
/// Writing C for the target fails on them (`Generator::new`), and
/// `croft check` reports each.
pub fn program_rules(program: &Program, target: &TargetConfig) -> Vec<TargetError> {
    let name = &target.name.name;
    let mut errors = Vec::new();

    if !target.debug {
        errors.extend(no_debug(program, name));
    }

    if is_z88dk(target.cc.as_deref()) {
        errors.extend(inexact_float(program, name));
    }

    errors.extend(past_max_length(program, target));

    // A value built up with no `Length` of its own is the same on every
    // target, but it's found here, with the program's own checks, so it's
    // reported whether `main` reaches it or not.
    errors.extend(crate::program::built_up::built_up_errors(program));

    errors
}

/// The first built-in `Length` whose most is more than the target's
/// `max_length`, the most a string, `Bytes`, list, map or set holds there.
fn past_max_length(program: &Program, target: &TargetConfig) -> Option<TargetError> {
    let most = i64::from(target.max_length);

    let first = (program.facts.lengths.iter())
        .filter(|length| length.most > most)
        .min_by_key(|length| (length.span.source.0, length.span.line, length.span.column))?;

    let name = &target.name.name;

    Some(TargetError {
        message: format!(
            "`{}` is more than target `{name}`'s `max_length` ({most}): use a smaller `Length`, or raise `max_length` under `[target.{name}]` in croft.toml",
            first.text
        ),
        span: Some(first.span),
    })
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

/// The bits a `Float` built with z88dk keeps for its digits. Its `Float`
/// has 32 bits, as a C `float` has, and 24 of them hold the digits.
const Z88DK_FLOAT_DIGITS: u32 = 24;

/// Whether a target's `cc` builds its C with z88dk, perhaps through Docker.
fn is_z88dk(cc: Option<&str>) -> bool {
    let (compiler, _) = croft_analysis::manifest::compiler_layout(cc);

    matches!(compiler.as_deref(), Some("zcc" | "zsdcc" | "sccz80"))
}

/// The first whole-number literal used as a `Float` that z88dk's `Float`
/// can't hold exactly, such as `16777217`. On desktop machines a `Float`
/// is a C `double`, which holds every whole number up to 2^53, so only a
/// z88dk target has this rule.
fn inexact_float(program: &Program, target: &str) -> Option<TargetError> {
    let first = (program.facts.whole_floats.iter())
        .filter(|literal| !held_exactly(literal.number, Z88DK_FLOAT_DIGITS))
        .min_by_key(|literal| {
            (
                literal.span.source.0,
                literal.span.line,
                literal.span.column,
            )
        })?;

    Some(TargetError {
        message: format!(
            "`{number}` can't be held exactly by a `Float` on target `{target}`, since z88dk gives a `Float` {Z88DK_FLOAT_DIGITS} bits for its digits: use a number nearer 0, or write `{number}.0` if the nearest `Float` will do",
            number = first.number,
        ),
        span: Some(first.span),
    })
}

/// Whether a floating-point number with `digits` bits for its digits holds
/// `number` exactly: its bits from the highest one set to the lowest fit.
fn held_exactly(number: i64, digits: u32) -> bool {
    let magnitude = number.unsigned_abs();

    if magnitude == 0 {
        return true;
    }

    (magnitude >> magnitude.trailing_zeros()) < (1 << digits)
}
