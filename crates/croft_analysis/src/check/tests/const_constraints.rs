//! Constraints on a constant, `const MAX_N: Int where Range(0, 9) = 3`:
//! its value is known when the program is compiled, so `croft check`
//! reports one that breaks them.

use super::{assert_error, errors};

/// A shop context holding `extra`.
fn shop(extra: &str) -> String {
    format!(
        "module shop\n\
         error Closed {{}}\n\
         @constraint\nfn Small(count: Int): Bool {{ count < 10 }}\n\
         @constraint\nfn Below(count: Int, most: Int): Bool {{ count < most }}\n\
         {extra}\n"
    )
}

#[test]
fn a_constant_that_keeps_its_constraints_is_accepted() {
    let source = shop(
        "const MAX_N: Int & Range(0, 9) = 3\n\
         const INTRO: String & Length(0, 400) = \"Welcome to the shop.\"\n\
         const FEW: Int & Small = MAX_N + 1\n\
         const LESS: Int & Below(MAX_N) = 2\n\
         const SIZES: List<Int & Range(1, 9)> & Length(1, 4) = [1, 2]",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn a_constant_that_breaks_a_range_is_an_error() {
    assert_error(
        &shop("const MAX_N: Int & Range(0, 9) = 12"),
        "`MAX_N` is `12`, which breaks `Range(0, 9)`",
    );
}

#[test]
fn a_constant_worked_out_from_others_is_checked_too() {
    assert_error(
        &shop("const LOW: Int = 7\nconst MAX_N: Int & Range(0, 9) = LOW * 2"),
        "`MAX_N` is `14`, which breaks `Range(0, 9)`",
    );
}

#[test]
fn a_constant_string_longer_than_its_length_is_an_error() {
    assert_error(
        &shop("const CODE: String & Length(0, 3) = \"ABCD\""),
        "`CODE` is `\"ABCD\"`, which breaks `Length(0, 3)`",
    );
}

#[test]
fn a_constant_that_breaks_a_named_constraint_is_an_error() {
    assert_error(
        &shop("const FEW: Int & Small = 12"),
        "`FEW` is `12`, which breaks `Small`",
    );
}

#[test]
fn a_constraint_argument_naming_a_constant_says_its_value() {
    assert_error(
        &shop("const MOST: Int = 5\nconst LESS: Int & Below(MOST) = 8"),
        "`LESS` is `8`, which breaks `Below(MOST)`",
    );
}

#[test]
fn a_constant_list_item_that_breaks_its_item_constraint_is_an_error() {
    assert_error(
        &shop("const SIZES: List<Int & Range(1, 9)> = [1, 12]"),
        "`SIZES` holds `12`, which breaks `Range(1, 9)`",
    );
}

#[test]
fn a_constant_constraint_cannot_fail_with_an_error() {
    assert_error(
        &shop("const MAX_N: Int & Range(0, 9) or Closed = 3"),
        "only a parameter's constraint can fail with an error: a constant's value is \
         known when the program is compiled, so `Range(0, 9)` must hold",
    );
}

#[test]
fn a_constraint_on_a_constant_of_another_type_is_an_error() {
    assert_error(
        &shop("const NAME: String & Small = \"Lamp\""),
        "`Small` checks an `Int` and can't be used on a `String`",
    );
}

/// A string, `Bytes` or list of `count` repeats of `item`, written as a
/// constant's value.
fn repeated(item: &str, count: usize, separator: &str) -> String {
    vec![item; count].join(separator)
}

#[test]
fn a_string_constant_as_long_as_a_string_holds_is_accepted() {
    let text = repeated("a", 32, "");

    assert_eq!(
        errors(&shop(&format!("const CODE: String = \"{text}\""))),
        Vec::<String>::new()
    );
}

#[test]
fn a_long_string_constant_with_a_length_is_accepted() {
    let text = repeated("a", 54, "");

    assert_eq!(
        errors(&shop(&format!(
            "const CODE: String & Length(0, 54) = \"{text}\""
        ))),
        Vec::<String>::new()
    );
}

#[test]
fn a_bytes_constant_as_long_as_bytes_hold_is_accepted() {
    let values = repeated("7", 64, ", ");

    assert_eq!(
        errors(&shop(&format!("const RAW: Bytes = [{values}]"))),
        Vec::<String>::new()
    );
}

#[test]
fn a_list_constant_as_long_as_a_list_holds_is_accepted() {
    let items = repeated("3", 16, ", ");

    assert_eq!(
        errors(&shop(&format!("const SIZES: List<Int> = [{items}]"))),
        Vec::<String>::new()
    );
}
