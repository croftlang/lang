//! A standard module written wrongly, such as `std.tiem` for `std.time`:
//! the error says there's no such standard module and suggests the closest
//! one, or lists them all when none is close.

use super::{assert_error, check_files};

/// A program whose context `Shop` has `items` in it, and a `Program` context that runs it.
fn program(items: &str) -> Vec<String> {
    let items = items.replacen("fn count", "@export\nfn count", 1);
    let shop = format!(
        "module shop\n\
         {items}\n\
         "
    );

    let main = "module program\nimport { count } from shop\nimport { print } from std.console\n@io\nfn run(): Unit { print(count().to_string()) } \n";

    check_files(&[&shop, main]).err().unwrap_or_default()
}

/// The one error checking `items` in `Shop` reports.
fn assert_program_error(items: &str, expected: &str) {
    assert_eq!(program(items), vec![expected.to_string()]);
}

#[test]
fn suggests_the_standard_context_a_misspelt_type_meant() {
    assert_program_error(
        "fn count(): Int {\n\
             let day: Option<std.tiem.Date> = None\n\
             1\n\
         }",
        "there's no standard module `std.tiem`; did you mean `std.time`?",
    );
}

#[test]
fn suggests_the_standard_context_a_misspelt_built_in_type_meant() {
    assert_error(
        "module shop\nfn f(prices: std.colections.Map<String, Int>): Int { prices.length() }\n",
        "there's no standard module `std.colections`; did you mean `std.collections`?",
    );
}

#[test]
fn suggests_the_standard_context_written_in_the_wrong_case() {
    assert_error(
        "module shop\nfn f(day: Std.Time.Date): Int { 0 }\n",
        "standard modules are written in lowercase now: `std.time`",
    );
}

#[test]
fn lists_the_standard_contexts_when_none_is_close() {
    assert_error(
        "module shop\nfn f(day: std.calendar.Date): Int { 0 }\n",
        "there's no standard module `std.calendar`; the standard modules are \
         `std.collections`, `std.console`, `std.curl_http`, `std.encoding`, `std.files`, \
         `std.http`, `std.numbers`, `std.random`, `std.seeded_random`, `std.socket_server`, \
         `std.stdio_files`, `std.system_clock`, `std.system_random`, `std.text` and `std.time`",
    );
}

#[test]
fn suggests_the_standard_context_of_a_misspelt_function() {
    assert_program_error(
        "fn count(): Int {\n  std.tiem.days_between(\n\
               std.time.Date { year: 2024, month: 1, day: 1 },\n\
               std.time.Date { year: 2024, month: 1, day: 3 }\n\
           )\n}",
        "there's no standard module `std.tiem`; did you mean `std.time`?",
    );
}

#[test]
fn suggests_the_standard_context_of_a_misspelt_variant() {
    assert_program_error(
        "fn lookup(): Result<Int, std.files.FileError> { Err(std.fiels.FileError.NotFound) }\n\
         fn count(): Int { 1 }",
        "there's no standard module `std.fiels`; did you mean `std.files`?",
    );
}

#[test]
fn suggests_the_standard_context_of_a_misspelt_error_written_without_its_enum() {
    assert_program_error(
        "fn lookup(): Result<Int, std.files.FileError> { Err(std.fiels.NotFound) }\n\
         fn count(): Int { 1 }",
        "there's no standard module `std.fiels`; did you mean `std.files`?",
    );
}

#[test]
fn suggests_the_standard_context_of_a_misspelt_variant_with_fields() {
    assert_program_error(
        "fn count(): Int {\n\
             let day = std.tiem.Date { year: 2024, month: 1, day: 1 }\n\
             1\n\
         }",
        "there's no standard module `std.tiem`; did you mean `std.time`?",
    );
}

#[test]
fn suggests_the_standard_context_a_context_imports_from() {
    assert_program_error(
        "import { Date } from std.tiem\n fn count(): Int { 1 }",
        "there's no standard module `std.tiem`; did you mean `std.time`?",
    );
}

#[test]
fn suggests_the_built_in_standard_context_the_domain_imports_from() {
    let shop = "module shop\n@export\nfn count(): Int { 1 }\n";

    let main = "module program\nimport { count } from shop\nimport { trim } from std.txt\nimport { print } from std.console\n@io\nfn run(): Unit { print(count().to_string()) } \n";

    assert_eq!(
        check_files(&[shop, main]).err().unwrap_or_default(),
        vec!["there's no standard module `std.txt`; did you mean `std.text`?".to_string()]
    );
}

#[test]
fn keeps_naming_a_missing_type_in_a_standard_context_that_exists() {
    assert_error(
        "module shop\nfn f(day: std.time.Datee): Int { 0 }\n",
        "`std.time` has no type `Datee`; it has `Date` and `Time`",
    );
}

#[test]
fn suggests_the_standard_context_of_a_misspelt_variant_in_a_match_arm() {
    assert_program_error(
        "fn label(error: std.files.FileError): Int {\n  match error {\n\
               std.fiels.FileError.NotFound -> 1\n\
               _ -> 2\n  }\n\
         }\n\
         fn count(): Int { 1 }",
        "there's no standard module `std.fiels`; did you mean `std.files`?",
    );
}

#[test]
fn suggests_the_standard_context_a_port_call_is_written_with() {
    assert_program_error(
        "fn count(): Int { 1 }\n\
         @io\nfn tick(): Int { std.tiem.elapsed() }",
        "there's no standard module `std.tiem`; did you mean `std.time`?",
    );
}

/// The same suggestion for a variant written in full inside `Err(...)`.
#[test]
fn suggests_the_standard_context_of_a_misspelt_variant_inside_err() {
    assert_program_error(
        "fn open(): Result<Int, std.files.FileError> { 1 }\n\
         fn label(): Int {\n  match open() {\n\
               Ok(n) -> n\n\
               Err(std.fiels.FileError.NotFound) -> 1\n\
               Err(other) -> 2\n  }\n\
         }\n\
         fn count(): Int { 1 }",
        "there's no standard module `std.fiels`; did you mean `std.files`?",
    );
}
