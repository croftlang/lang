//! How much a `Length` asks for depends on the target: each has its own
//! `max_length`. So `croft check` reports no `Length` as too long for every
//! program, and keeps each one whose most is known for the target's rules.

use super::{check_files, errors};

/// A context with `extra` declared inside it.
fn shipping(extra: &str) -> String {
    format!(
        "module shipping\n\
         import {{ Map, Set }} from std.collections\n\
         const MOST_LEGS: Int = 70000\n\
         {extra}\n"
    )
}

/// A context with a service whose body is `body`.
fn service(body: &str) -> String {
    shipping(&format!(" fn run(): Int {{\n{body}\n}} "))
}

/// Each `Length` with a known most in `source`, as written and worked out.
fn kept_lengths(source: &str) -> Vec<(String, i64)> {
    let program = check_files(&[source]).expect("no errors");

    (program.facts.lengths.iter())
        .map(|length| (length.text.clone(), length.most))
        .collect()
}

/// A `Length` past 65535 on a string, `Bytes`, list, map or set isn't an
/// error until a target says its `max_length` is less.
#[test]
fn a_length_past_65535_is_no_error_without_a_target() {
    let body = "let items: List<Int> & Length(0, 70000) = []\n\
                let text: String & Length(0, MOST_LEGS) = \"\"\n\
                items.length() + text.length()";

    assert_eq!(errors(&service(body)), Vec::<String>::new());

    let fields = shipping(
        "struct Ports { names: Map<Int, String & Length(0, 32)> & Length(0, 65536), seen: Set<Int> & Length(0, 100000), data: Bytes & Length(70000) }",
    );

    assert_eq!(errors(&fields), Vec::<String>::new());
}

/// Every built-in `Length` whose most is known is kept, worked out from
/// constants, on lets, fields, parameters, results and the items
/// of a list. One whose most is known only while the program runs isn't.
#[test]
fn each_length_with_a_known_most_is_kept() {
    let source = shipping(
        "struct CargoId: String & Length(0, 12)\n\
         struct Cargo { id: CargoId }\n\
         struct Note { text: String & Length(0, 70000) }\n\
         fn count(legs: List<Int> & Length(MOST_LEGS)): Int { legs.length() }\n\
         fn names(all: List<String & Length(0, 100000)>): List<String> & Length(0, 8) { [] }\n\
         fn longest(most: Int, text: String & Length(0, most)): Int { text.length() }",
    );

    // The standard console's own `Length`s are kept too.
    let mut kept = kept_lengths(&source);
    kept.sort();
    kept.dedup();

    assert_eq!(
        kept,
        vec![
            ("Length(0, 100000)".to_string(), 100000),
            ("Length(0, 12)".to_string(), 12),
            ("Length(0, 65535)".to_string(), 65535),
            ("Length(0, 70000)".to_string(), 70000),
            ("Length(0, 8)".to_string(), 8),
            ("Length(0, TEXT_LENGTH)".to_string(), 32),
            ("Length(MOST_LEGS)".to_string(), 70000),
        ]
    );
}
