//! Whole numbers as `match` patterns: `0`, `-1`, `0x4F` or `1_000`, on an
//! `Int` or inside another pattern's brackets. `_` handles the rest, unless
//! the value's `Range` is small enough and every number in it has an arm.

use super::{assert_error, errors};

/// A shipping context with an enum and a function giving back an optional
/// number, with `extra` added.
fn depot(extra: &str) -> String {
    format!(
        "context Depot {{\n\
         error Lost\n\
         error Held {{ bay: Int }}\n\
         enum Status {{ Waiting, Shipped(crates: Int) }}\n\
         fn first_bay(): Option<Int> = Some(1)\n\
         fn held(): Result<Int, Held> = Err(Held {{ bay: 4 }})\n\
         {extra}\n}}"
    )
}

/// A function `label` giving back an `Int` from a `match` on `subject`,
/// whose parameter `bay` is written `bay`, with `arms` one per line.
fn label(bay: &str, subject: &str, arms: &[&str]) -> String {
    depot(&format!(
        "fn label({bay}): Int = match {subject} {{\n{}\n}}",
        arms.join("\n")
    ))
}

#[test]
fn matches_whole_numbers_written_any_way_a_number_can_be() {
    let arms = [
        "0 -> 1",
        "-1 -> 2",
        "0x4F -> 3",
        "0b1010 -> 4",
        "1_000 -> 5",
        "_ -> 6",
    ];

    assert_eq!(
        errors(&label("bay: Int", "bay", &arms)),
        Vec::<String>::new()
    );
}

#[test]
fn needs_an_arm_for_the_numbers_left() {
    assert_error(
        &label("bay: Int", "bay", &["0 -> 1", "1 -> 2"]),
        "this match doesn't handle every number: add a `_` arm for the rest",
    );
}

#[test]
fn reports_the_same_number_twice() {
    assert_error(
        &label("bay: Int", "bay", &["16 -> 1", "0x10 -> 2", "_ -> 3"]),
        "`16` is handled more than once",
    );
}

#[test]
fn needs_no_underscore_when_every_number_in_the_range_has_an_arm() {
    let bay = "bay: Int where Range(0, 2)";

    assert_eq!(
        errors(&label(bay, "bay", &["0 -> 1", "1 -> 2", "2 -> 3"])),
        Vec::<String>::new()
    );

    assert_eq!(
        errors(&label(bay, "bay + 1", &["1 -> 1", "2 -> 2", "3 -> 3"])),
        Vec::<String>::new()
    );
}

#[test]
fn names_the_numbers_left_in_a_small_range() {
    assert_error(
        &label("bay: Int where Range(0, 3)", "bay", &["0 -> 1", "2 -> 2"]),
        "this match doesn't handle `1`, `3`",
    );
}

#[test]
fn reports_an_underscore_after_every_number_in_the_range() {
    assert_error(
        &label(
            "bay: Int where Range(-1, 0)",
            "bay",
            &["-1 -> 1", "0 -> 2", "_ -> 3"],
        ),
        "every number from -1 to 0 is already handled, so `_` is never reached",
    );
}

#[test]
fn needs_an_underscore_for_a_range_of_more_than_256_numbers() {
    let arms: Vec<String> = (0..=256).map(|n| format!("{n} -> 1")).collect();
    let arms: Vec<&str> = arms.iter().map(String::as_str).collect();

    assert_error(
        &label("bay: Int where Range(0, 256)", "bay", &arms),
        "this match doesn't handle every number: add a `_` arm for the rest",
    );
}

#[test]
fn reads_the_range_of_a_field() {
    let source = depot(
        "value Dock { bay: Int where Range(1, 2) }\n\
         fn label(dock: Dock): Int = match dock.bay {\n1 -> 10\n2 -> 20\n}",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn reports_a_number_outside_the_range() {
    assert_error(
        &label(
            "bay: Int where Range(0, 3)",
            "bay",
            &["0 -> 1", "9 -> 2", "_ -> 3"],
        ),
        "`bay` is only ever 0 to 3, so `9` never matches",
    );
}

#[test]
fn reports_a_number_on_a_value_that_isnt_an_int() {
    assert_error(
        &label("status: Status", "status", &["0 -> 1", "_ -> 2"]),
        "`0` can't match `Status`, which isn't an `Int`",
    );
}

#[test]
fn suggests_some_for_a_number_on_an_optional_int() {
    assert_error(
        &label("bay: Int", "first_bay()", &["0 -> 1", "_ -> 2"]),
        "`0` can't match `Option<Int>`, which isn't an `Int`: write `Some(0)`",
    );
}

#[test]
fn reports_a_number_past_32_bits() {
    assert_error(
        &label("bay: Int", "bay", &["4294967296 -> 1", "_ -> 2"]),
        "`4294967296` doesn't fit in 32 bits, the size of an `Int`",
    );
}

#[test]
fn reports_a_name_where_a_number_goes() {
    assert_error(
        &label("bay: Int", "bay", &["Zero -> 1", "_ -> 2"]),
        "`Zero` isn't a number: an `Int` is matched with numbers such as `0`, and `_` for the rest",
    );
}

#[test]
fn can_match_on_an_int_that_isnt_a_name() {
    assert_eq!(
        errors(&label("bay: Int", "bay * 2", &["0 -> 1", "_ -> 2"])),
        Vec::<String>::new()
    );
}

#[test]
fn matches_numbers_inside_brackets_and_braces() {
    let arms = ["Some(0) -> 1", "Some(-2) -> 2", "Some(n) -> n", "None -> 0"];
    assert_eq!(
        errors(&label("bay: Int", "first_bay()", &arms)),
        Vec::<String>::new()
    );

    let arms = ["Waiting -> 0", "Shipped(0) -> 1", "Shipped(n) -> n"];
    assert_eq!(
        errors(&label("status: Status", "status", &arms)),
        Vec::<String>::new()
    );

    let arms = ["Err(Held { bay: 0 }) -> 1", "Err(other) -> 2", "Ok(n) -> n"];
    assert_eq!(
        errors(&label("bay: Int", "held()", &arms)),
        Vec::<String>::new()
    );
}

#[test]
fn needs_a_binding_or_underscore_beside_numbers_inside_brackets() {
    assert_error(
        &label("bay: Int", "first_bay()", &["Some(0) -> 1", "None -> 0"]),
        "this match doesn't handle `Some`",
    );

    assert_error(
        &label(
            "bay: Int",
            "first_bay()",
            &["Some(0) -> 1", "Some(0) -> 2", "_ -> 0"],
        ),
        "`Some(0)` is handled more than once",
    );
}

#[test]
fn reports_a_number_inside_brackets_on_a_field_that_isnt_an_int() {
    assert_error(
        &depot(
            "enum Crate { Holds(status: Status) }\n\
             fn label(held: Crate): Int = match held {\nHolds(0) -> 1\n_ -> 2\n}",
        ),
        "`0` can't match `Status`, which isn't an `Int`",
    );
}

#[test]
fn needs_no_underscore_for_a_remainder_of_a_number_never_below_zero() {
    let arms = ["0 -> 1", "1 -> 2", "2 -> 3", "3 -> 4"];

    assert_eq!(
        errors(&label("bay: Int where Range(0, 1000)", "bay % 4", &arms)),
        Vec::<String>::new()
    );

    assert_eq!(
        errors(&label(
            "bay: Int where Range(5, 1000)",
            "(bay + 1) % 4",
            &arms
        )),
        Vec::<String>::new()
    );
}

#[test]
fn reads_a_remainder_by_a_constant() {
    let source = depot(
        "const BAYS: Int = 2\n\
         fn label(bay: Int where Range(0, 9)): Int = match bay % BAYS {\n0 -> 10\n1 -> 20\n}",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn reads_a_remainder_of_a_length_or_a_field() {
    let source =
        depot("fn label(bays: List<Int>): Int = match bays.length() % 2 {\n0 -> 10\n1 -> 20\n}");

    assert_eq!(errors(&source), Vec::<String>::new());

    let source = depot(
        "value Dock { bay: Int where Range(0, 40) }\n\
         fn label(dock: Dock): Int = match dock.bay % 2 {\n0 -> 10\n1 -> 20\n}",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn needs_an_underscore_for_a_remainder_that_can_be_below_zero() {
    let arms = ["0 -> 1", "1 -> 2", "2 -> 3", "3 -> 4"];
    let message = "this match doesn't handle every number: add a `_` arm for the rest";

    assert_error(&label("bay: Int", "bay % 4", &arms), message);
    assert_error(
        &label("bay: Int where Range(-1, 1000)", "bay % 4", &arms),
        message,
    );
    assert_error(
        &label("bay: Int where Range(0, 1000)", "bay % -4", &arms),
        message,
    );
}

#[test]
fn reports_a_number_a_remainder_never_reaches() {
    assert_error(
        &label(
            "bay: Int where Range(0, 2)",
            "bay % 4",
            &["0 -> 1", "1 -> 2", "2 -> 3", "3 -> 4"],
        ),
        "`bay % 4` is only ever 0 to 2, so `3` never matches",
    );

    assert_error(
        &label(
            "bay: Int where Range(0, 1000)",
            "bay % 4",
            &["0 -> 1", "1 -> 2", "2 -> 3", "3 -> 4", "_ -> 5"],
        ),
        "every number from 0 to 3 is already handled, so `_` is never reached",
    );
}
