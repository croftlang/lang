//! Constraints on a constant, `const MAX_N: Int where Range(0, 9) = 3`:
//! its value is known when the program is compiled, so `croft check`
//! reports one that breaks them.

use super::{assert_error, errors};

/// A shop context holding `extra`.
fn shop(extra: &str) -> String {
    format!(
        "context Shop {{\n\
         error Closed\n\
         constraint Small(count: Int) = count < 10\n\
         constraint Below(count: Int, most: Int) = count < most\n\
         {extra}\n}}"
    )
}

#[test]
fn a_constant_that_keeps_its_constraints_is_accepted() {
    let source = shop(
        "const MAX_N: Int where Range(0, 9) = 3\n\
         const INTRO: String where Length(0, 400) = \"Welcome to the shop.\"\n\
         const FEW: Int where Small = MAX_N + 1\n\
         const LESS: Int where Below(MAX_N) = 2\n\
         const SIZES: List<Int> where Length(1, 4), each Range(1, 9) = [1, 2]",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn a_constant_that_breaks_a_range_is_an_error() {
    assert_error(
        &shop("const MAX_N: Int where Range(0, 9) = 12"),
        "`MAX_N` is `12`, which breaks `Range(0, 9)`",
    );
}

#[test]
fn a_constant_worked_out_from_others_is_checked_too() {
    assert_error(
        &shop("const LOW: Int = 7\nconst MAX_N: Int where Range(0, 9) = LOW * 2"),
        "`MAX_N` is `14`, which breaks `Range(0, 9)`",
    );
}

#[test]
fn a_constant_string_longer_than_its_length_is_an_error() {
    assert_error(
        &shop("const CODE: String where Length(0, 3) = \"ABCD\""),
        "`CODE` is `\"ABCD\"`, which breaks `Length(0, 3)`",
    );
}

#[test]
fn a_constant_that_breaks_a_named_constraint_is_an_error() {
    assert_error(
        &shop("const FEW: Int where Small = 12"),
        "`FEW` is `12`, which breaks `Small`",
    );
}

#[test]
fn a_constraint_argument_naming_a_constant_says_its_value() {
    assert_error(
        &shop("const MOST: Int = 5\nconst LESS: Int where Below(MOST) = 8"),
        "`LESS` is `8`, which breaks `Below(MOST)`",
    );
}

#[test]
fn a_constant_list_item_that_breaks_each_is_an_error() {
    assert_error(
        &shop("const SIZES: List<Int> where each Range(1, 9) = [1, 12]"),
        "`SIZES` is `[1, 12]`, which breaks `each Range(1, 9)`",
    );
}

#[test]
fn a_constant_constraint_cannot_fail_with_an_error() {
    assert_error(
        &shop("const MAX_N: Int where Range(0, 9) or Closed = 3"),
        "only a parameter's constraint can fail with an error: a constant's value is \
         known when the program is compiled, so `Range(0, 9)` must hold",
    );
}

#[test]
fn each_on_a_constant_that_isnt_a_list_is_an_error() {
    assert_error(
        &shop("const MAX_N: Int where each Range(0, 9) = 3"),
        "`each` can only be used on a list",
    );
}

#[test]
fn a_constraint_on_a_constant_of_another_type_is_an_error() {
    assert_error(
        &shop("const NAME: String where Small = \"Lamp\""),
        "`Small` checks an `Int` and can't be used on a `String`",
    );
}
