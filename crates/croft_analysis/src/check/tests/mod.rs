//! Tests for the checker, and helpers that check sources and give back their errors.

mod adapter_c;
mod adapters;
mod arguments;
mod arithmetic;
mod bodies;
mod boundary;
mod calls;
mod chains;
mod channels;
mod closures;
mod collections;
mod const_constraints;
mod constraint_argument_names;
mod constraint_functions;
mod constraint_types;
mod context_generics;
mod cycles;
mod debug;
mod declarations;
mod effects;
mod encoding;
mod endless_loops;
mod enum_variant_limits;
mod error_declarations;
mod error_fields;
mod failing_constraints;
mod files;
mod float_exponents;
mod functions;
mod generics;
mod held_errors;
mod hidden_fields;
mod import_aliases;
mod included_enums;
mod interpolation;
mod io;
mod io_signatures;
mod known_constraints;
mod length_limits;
mod let_constraints;
mod let_ranges;
mod machines;
mod manifest;
mod misspelt_contexts;
mod modules;
mod number_patterns;
mod numbers;
mod packages;
mod pattern_prefixes;
mod patterns;
mod places_past_length;
mod qualified_types;
mod record_patterns;
mod recursion;
mod references;
mod required_lengths;
mod results;
mod signatures;
mod single_value_constraints;
mod standard;
mod starting_values;
mod target_constants;
mod tasks;
mod text;
mod to_float_hints;
mod type_argument_constraints;
mod type_cycles;
mod whole_decimals;
mod whole_floats;
mod zero_argument_methods;

use croft_syntax::{parse, SourceId};

use crate::program::Program;

/// Checks several files as one program. A source with several `module`
/// header lines is several files, one starting at each.
fn check_files(sources: &[&str]) -> Result<Program, Vec<String>> {
    let files = (sources.iter().flat_map(|source| split_modules(source)))
        .enumerate()
        .map(|(index, source)| parse(&source, SourceId(index as u32)).expect("valid syntax"))
        .collect();

    super::check(files, None)
        .map_err(|errors| errors.into_iter().map(|error| error.message).collect())
}

/// `source` split into files, a new one at each `module` header line after
/// the first line, so a test can write several modules in one string.
fn split_modules(source: &str) -> Vec<String> {
    let mut files: Vec<String> = Vec::new();

    for line in source.split_inclusive('\n') {
        let starts = line.starts_with("module ") && !files.is_empty();

        if starts || files.is_empty() {
            files.push(String::new());
        }

        files.last_mut().expect("a file").push_str(line);
    }

    files
}

/// Parses `source`, split into files as `check_files` does, with source ids
/// counting up from `first`.
fn parse_modules(source: &str, first: u32) -> Vec<croft_syntax::ast::File> {
    (split_modules(source).iter().enumerate())
        .map(|(index, text)| parse(text, SourceId(first + index as u32)).expect("valid syntax"))
        .collect()
}

/// The errors checking `source` reports, or none.
fn errors(source: &str) -> Vec<String> {
    match check_files(&[source]) {
        Ok(_) => Vec::new(),
        Err(errors) => errors,
    }
}

/// Asserts that checking `source` reports exactly `expected`.
fn assert_error(source: &str, expected: &str) {
    assert_eq!(errors(source), vec![expected.to_string()]);
}

/// A small valid context to add declarations to. It has a bare `Room`
/// holding a `RoomId`, unless `extra` declares its own.
fn dungeon(extra: &str) -> String {
    let room = if extra.contains("struct Room ") {
        ""
    } else {
        "struct Room { id: RoomId }"
    };

    format!(
        "module dungeon\n\
         struct RoomId: Int & Range(1, 20)\n\
         struct Position {{ x: Int, y: Int }}\n\
         {room}\n\
         {extra}\n"
    )
}
