//! Tests for the checker, and helpers that check sources and give back their errors.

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
mod constraint_types;
mod context_generics;
mod cycles;
mod debug;
mod declarations;
mod domain;
mod effects;
mod encoding;
mod enum_variant_limits;
mod error_fields;
mod factories;
mod failing_constraints;
mod files;
mod float_exponents;
mod functions;
mod generics;
mod held_errors;
mod hidden_fields;
mod identity_values;
mod import_aliases;
mod included_enums;
mod interpolation;
mod known_constraints;
mod length_limits;
mod let_constraints;
mod let_ranges;
mod machines;
mod manifest;
mod misspelt_contexts;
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
mod results;
mod saved_fields;
mod service_signatures;
mod services;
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

/// Checks several files as one program.
fn check_files(sources: &[&str]) -> Result<Program, Vec<String>> {
    let files = sources
        .iter()
        .enumerate()
        .map(|(index, source)| parse(source, SourceId(index as u32)).expect("valid syntax"))
        .collect();

    super::check(files, None)
        .map_err(|errors| errors.into_iter().map(|error| error.message).collect())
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

/// A small valid context to add declarations to. It has a bare `Room` for
/// `RoomId` to identify, unless `extra` declares its own.
fn dungeon(extra: &str) -> String {
    let room = if extra.contains("aggregate Room") {
        ""
    } else {
        "aggregate Room { id: RoomId }"
    };

    format!(
        "context Dungeon {{\n\
         identity RoomId for Room: Int where Range(1, 20)\n\
         value Position {{ x: Int, y: Int }}\n\
         {room}\n\
         {extra}\n}}"
    )
}
