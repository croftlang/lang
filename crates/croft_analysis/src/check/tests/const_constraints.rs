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

/// A string, `Bytes` or list of `count` repeats of `item`, written as a
/// constant's value.
fn repeated(item: &str, count: usize, separator: &str) -> String {
    vec![item; count].join(separator)
}

#[test]
fn a_string_constant_longer_than_a_string_holds_is_an_error() {
    let text = "<svg viewBox='0 0 16 16' width='20' height='20'></svg>";

    assert_error(
        &shop(&format!("const ICON: String = \"{text}\"")),
        "`ICON` is 54 characters long, but a string constant without a `Length` holds up to \
         32. Add one that fits it, such as `where Length(0, 54)`.",
    );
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
            "const CODE: String where Length(0, 54) = \"{text}\""
        ))),
        Vec::<String>::new()
    );
}

#[test]
fn a_string_constant_naming_a_long_one_is_measured_too() {
    let text = repeated("a", 40, "");

    assert_error(
        &shop(&format!(
            "const LONG: String where Length(0, 40) = \"{text}\"\nconst COPY: String = LONG"
        )),
        "`COPY` is 40 characters long, but a string constant without a `Length` holds up to \
         32. Add one that fits it, such as `where Length(0, 40)`.",
    );
}

#[test]
fn a_bytes_constant_longer_than_bytes_hold_is_an_error() {
    let values = repeated("7", 70, ", ");

    assert_error(
        &shop(&format!("const RAW: Bytes = [{values}]")),
        "`RAW` is 70 bytes long, but a `Bytes` constant without a `Length` holds up to 64. \
         Add one that fits it, such as `where Length(0, 70)`.",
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
fn a_list_constant_longer_than_a_list_holds_is_an_error() {
    let items = repeated("3", 17, ", ");

    assert_error(
        &shop(&format!("const SIZES: List<Int> = [{items}]")),
        "`SIZES` has 17 items, but a list constant without a `Length` holds up to 16. Add one \
         that fits it, such as `where Length(0, 17)`.",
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

/// Checks `source` with a `croft.toml` holding `toml`, giving each error.
fn errors_with_manifest(source: &str, toml: &str) -> Vec<String> {
    let manifest = crate::Manifest::parse(toml, croft_syntax::SourceId(1)).expect("valid");
    let file = croft_syntax::parse(source, croft_syntax::SourceId(0)).expect("valid syntax");

    match crate::check(vec![file], Some(manifest)) {
        Ok(_) => Vec::new(),
        Err(errors) => errors.into_iter().map(|error| error.message).collect(),
    }
}

/// A target whose `strings_length` and `bytes_length` aren't the defaults
/// is named, with its own numbers.
#[test]
fn a_constant_is_measured_against_the_target_with_least_room() {
    let toml = "[package]\nname = \"shop\"\n\n[target.desktop]\n\n\
                [target.spectrum_48k]\nstrings_length = 16\nbytes_length = 8\n";
    let source = shop("const LINE: String = \"Rotterdam to Hamburg\"\nconst RAW: Bytes = [1, 2, 3, 4, 5, 6, 7, 8, 9]");

    let errors = errors_with_manifest(&source, toml);

    // The targets have nothing to run, which is reported too.
    assert_eq!(
        errors[..2],
        [
            "`LINE` is 20 characters long, but a string constant without a `Length` holds up \
             to 16 on the `spectrum_48k` target. Add one that fits it, such as \
             `where Length(0, 20)`."
                .to_string(),
            "`RAW` is 9 bytes long, but a `Bytes` constant without a `Length` holds up to 8 on \
             the `spectrum_48k` target. Add one that fits it, such as `where Length(0, 9)`."
                .to_string(),
        ]
    );
}

/// When every target's `strings_length` is more than the default, a string
/// constant that fits it is accepted.
#[test]
fn a_constant_that_fits_a_longer_strings_length_is_accepted() {
    let toml = "[package]\nname = \"shop\"\n\n[target.server]\nstrings_length = 64\n";
    let text = repeated("a", 64, "");
    let source = shop(&format!("const PAGE: String = \"{text}\""));

    let errors = errors_with_manifest(&source, toml);

    assert!(
        errors.iter().all(|error| !error.contains("PAGE")),
        "{errors:?}"
    );
}
