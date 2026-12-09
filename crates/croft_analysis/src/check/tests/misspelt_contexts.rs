//! A standard context written wrongly, such as `Std.Tiem` for `Std.Time`:
//! the error says there's no such standard context and suggests the closest
//! one, or lists them all when none is close.

use super::{assert_error, check_files};

/// A program whose context `Shop` has `items` in it, and a domain that runs it.
fn program(items: &str) -> Vec<String> {
    let shop = format!(
        "context Shop {{\n\
         export {{ count }}\n\
         {items}\n\
         }}"
    );

    let domain = "domain Program {\n\
         contexts { Shop }\n\
         import { count } from Shop\n\
         calls { Console }\n\
     } = Console.print(count().to_string())";

    check_files(&[&shop, domain]).err().unwrap_or_default()
}

/// The one error checking `items` in `Shop` reports.
fn assert_program_error(items: &str, expected: &str) {
    assert_eq!(program(items), vec![expected.to_string()]);
}

#[test]
fn suggests_the_standard_context_a_misspelt_type_meant() {
    assert_program_error(
        "fn count(): Int = {\n\
             let day: Option<Std.Tiem.Date> = None\n\
             1\n\
         }",
        "there's no standard context `Std.Tiem`; did you mean `Std.Time`?",
    );
}

#[test]
fn suggests_the_standard_context_a_misspelt_built_in_type_meant() {
    assert_error(
        "context Shop {\n fn f(prices: Std.Colections.Map<String, Int>): Int = prices.length()\n}",
        "there's no standard context `Std.Colections`; did you mean `Std.Collections`?",
    );
}

#[test]
fn suggests_the_standard_context_written_in_the_wrong_case() {
    assert_error(
        "context Shop {\n fn f(day: Std.time.Date): Int = 0\n}",
        "there's no standard context `Std.time`; did you mean `Std.Time`?",
    );
}

#[test]
fn lists_the_standard_contexts_when_none_is_close() {
    assert_error(
        "context Shop {\n fn f(day: Std.Calendar.Date): Int = 0\n}",
        "there's no standard context `Std.Calendar`; the standard contexts are \
         `Std.Collections`, `Std.Console`, `Std.Encoding`, `Std.Files`, `Std.Http`, \
         `Std.Numbers`, `Std.Random`, `Std.Storage`, `Std.Text` and `Std.Time`",
    );
}

#[test]
fn suggests_the_standard_context_of_a_misspelt_function() {
    assert_program_error(
        "fn count(): Int = Std.Tiem.days_between(\n\
             Std.Time.Date { year: 2024, month: 1, day: 1 },\n\
             Std.Time.Date { year: 2024, month: 1, day: 3 }\n\
         )",
        "there's no standard context `Std.Tiem`; did you mean `Std.Time`?",
    );
}

#[test]
fn suggests_the_standard_context_of_a_misspelt_variant() {
    assert_program_error(
        "fn lookup(): Result<Int, Std.Files.FileError> = Err(Std.Fiels.FileError.NotFound)\n\
         fn count(): Int = 1",
        "there's no standard context `Std.Fiels`; did you mean `Std.Files`?",
    );
}

#[test]
fn suggests_the_standard_context_of_a_misspelt_error_written_without_its_enum() {
    assert_program_error(
        "fn lookup(): Result<Int, Std.Files.FileError> = Err(Std.Fiels.NotFound)\n\
         fn count(): Int = 1",
        "there's no standard context `Std.Fiels`; did you mean `Std.Files`?",
    );
}

#[test]
fn suggests_the_standard_context_of_a_misspelt_variant_with_fields() {
    assert_program_error(
        "fn count(): Int = {\n\
             let day = Std.Tiem.Date { year: 2024, month: 1, day: 1 }\n\
             1\n\
         }",
        "there's no standard context `Std.Tiem`; did you mean `Std.Time`?",
    );
}

#[test]
fn suggests_the_standard_context_a_context_imports_from() {
    assert_program_error(
        "import { Date } from Std.Tiem\n fn count(): Int = 1",
        "there's no standard context `Std.Tiem`; did you mean `Std.Time`?",
    );
}

#[test]
fn suggests_the_built_in_standard_context_the_domain_imports_from() {
    let shop = "context Shop {\n export { count }\n fn count(): Int = 1\n}";

    let domain = "domain Program {\n\
         contexts { Shop }\n\
         import { count } from Shop\n\
         import { trim } from Std.Txt\n\
         calls { Console }\n\
     } = Console.print(count().to_string())";

    assert_eq!(
        check_files(&[shop, domain]).err().unwrap_or_default(),
        vec!["there's no standard context `Std.Txt`; did you mean `Std.Text`?".to_string()]
    );
}

#[test]
fn keeps_naming_a_missing_type_in_a_standard_context_that_exists() {
    assert_error(
        "context Shop {\n fn f(day: Std.Time.Datee): Int = 0\n}",
        "`Std.Time` has no type `Datee`; it has `Date` and `Time`",
    );
}

#[test]
fn suggests_the_standard_context_of_a_misspelt_variant_in_a_match_arm() {
    assert_program_error(
        "fn label(error: Std.Files.FileError): Int = match error {\n\
             Std.Fiels.FileError.NotFound -> 1\n\
             _ -> 2\n\
         }\n\
         fn count(): Int = 1",
        "there's no standard context `Std.Fiels`; did you mean `Std.Files`?",
    );
}

#[test]
fn suggests_the_standard_context_a_service_calls_a_port_from() {
    assert_program_error(
        "fn count(): Int = 1\n\
         service Now { fn run(): Int {\n\
             calls { Clock } from Std.Tiem\n\
         } = 1 }",
        "there's no standard context `Std.Tiem`; did you mean `Std.Time`?",
    );
}

/// The same suggestion for a variant written in full inside `Err(...)`.
#[test]
fn suggests_the_standard_context_of_a_misspelt_variant_inside_err() {
    assert_program_error(
        "fn open(): Result<Int, Std.Files.FileError> = 1\n\
         fn label(): Int = match open() {\n\
             Ok(n) -> n\n\
             Err(Std.Fiels.FileError.NotFound) -> 1\n\
             Err(other) -> 2\n\
         }\n\
         fn count(): Int = 1",
        "there's no standard context `Std.Fiels`; did you mean `Std.Files`?",
    );
}
