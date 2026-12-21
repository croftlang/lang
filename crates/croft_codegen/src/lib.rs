//! Generates portable C89 from a checked Croft program, for one target.

/// Reading the generated C back, for the size report.
mod c_source;
/// Writing the C for function bodies.
mod function;
/// The state shared by everything generated for one program.
mod generator;
/// C names for Croft declarations and types.
mod names;
/// The parts of the generated program outside function bodies.
mod program;
/// The memory size report.
mod report;
/// Suggested sizes, and the bytes they'd save, for `croft size` and the editor.
mod size_hints;
/// The rules a program keeps to be built for a target.
mod target_rules;
/// C type definitions and sizes.
mod types;
/// How much each value holds on a target, for the editor's hover.
mod value_sizes;

use croft_analysis::Program;

pub use generator::Generator;
pub use report::{
    generate_with_report, size_report, Capacities, FrameSize, InferredValue, SizeReport, Stack,
    StaticValue, TypeSize,
};
pub use size_hints::{size_hints, sizes_and_hints, SizeHint};
pub use target_rules::{program_rules, TargetError};
pub use value_sizes::{value_sizes, Holds, SizeSource, ValueSize, ValueSizes};

/// One generated file: its name and its contents.
pub struct GeneratedFile {
    pub name: String,
    pub contents: String,
}

/// Generates the C files for a program on one target, such as `desktop` or `spectrum_48k`.
pub fn generate(program: &Program, target: &str) -> Result<Vec<GeneratedFile>, String> {
    (Generator::new(program, target)?.generate()).map_err(|errors| located(program, &errors))
}

/// `errors`, each after its file, line and column, one to a line.
pub(crate) fn located(program: &Program, errors: &[TargetError]) -> String {
    let located: Vec<String> = errors.iter().map(|error| error.located(program)).collect();

    located.join("\n")
}
