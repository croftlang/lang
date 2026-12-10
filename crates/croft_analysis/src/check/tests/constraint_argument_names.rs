//! Named arguments to a constraint: each name matches one of the
//! constraint's parameters, after the value it checks, as names in a call do.

use super::{assert_error, errors};

/// A shop with two constraints of its own, with `extra` added inside it.
fn shop(extra: &str) -> String {
    format!(
        "context Shop {{\n\
         constraint AtMost(n: Int, most: Int) = n <= most\n\
         constraint Between(n: Int, low: Int, high: Int) = n >= low && n <= high\n\
         {extra}\n}}"
    )
}

#[test]
fn named_arguments_to_a_built_in_constraint_go_to_their_parameters() {
    let source =
        shop("fn count(): Int = {\n let stock: Int where Range(high: 99, low: 0) = 50\n stock\n }");

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn a_named_constraint_is_quoted_with_its_names_in_order() {
    let source = shop(
        "fn count(): Int = {\n let stock: Int where Range(high: 99, low: 0) = 120\n stock\n }",
    );

    assert_error(
        &source,
        "`stock` starts as `120`, which breaks `Range(low: 0, high: 99)`",
    );
}

#[test]
fn named_and_positional_arguments_cant_be_mixed() {
    let source = shop("fn count(amount: Int where Range(0, high: 9)): Int = amount");

    assert_eq!(
        errors(&source),
        vec!["name every argument to `Range` or none of them: `Range(low: 0, high: 9)`"]
    );
}

#[test]
fn named_arguments_to_a_declared_constraint_go_to_their_parameters() {
    let source = shop(
        "fn heal(amount: Int where Between(high: 50, low: 1)): Int = amount\n\
         fn treat(): Int = heal(70)\n\
         fn ease(): Int = heal(40)",
    );

    assert_eq!(
        errors(&source),
        vec!["`heal` is given `70` for `amount`, which breaks `Between(low: 1, high: 50)`"]
    );
}

#[test]
fn a_name_a_built_in_constraint_has_no_parameter_for_is_an_error() {
    let source = shop("fn heal(amount: Int where Range(nonsense: 0, high: 99)): Int = amount");

    assert_eq!(
        errors(&source),
        vec![
            "`Range` needs a value for `low`",
            "`Range` has no parameter `nonsense`",
        ]
    );
}

#[test]
fn a_name_a_declared_constraint_has_no_parameter_for_is_an_error() {
    let source = shop("fn hurt(amount: Int where AtMost(mst: 4)): Int = amount");

    assert_eq!(
        errors(&source),
        vec![
            "`AtMost` needs a value for `most`",
            "`AtMost` has no parameter `mst`",
        ]
    );
}

#[test]
fn the_checked_value_cant_be_named() {
    let source = shop("fn hurt(amount: Int where AtMost(n: 4)): Int = amount");

    assert_eq!(
        errors(&source),
        vec![
            "`AtMost` needs a value for `most`",
            "`AtMost` has no parameter `n`",
        ]
    );
}

#[test]
fn a_parameter_given_twice_is_an_error() {
    let source = shop("fn harm(amount: Int where Between(low: 1, low: 2)): Int = amount");

    assert_eq!(
        errors(&source),
        vec![
            "`Between` needs a value for `high`",
            "`low` is given more than once",
        ]
    );
}

#[test]
fn a_mix_that_doesnt_fit_the_parameters_shows_no_fix() {
    let source = shop("fn harm(amount: Int where Range(0, 9, 4, high: 3)): Int = amount");

    assert_eq!(
        errors(&source),
        vec!["name every argument to `Range` or none of them"]
    );
}

#[test]
fn a_named_length_takes_both_ends() {
    let source = shop("fn name(text: String where Length(high: 4)): String = text");

    assert_eq!(errors(&source), vec!["`Length` needs a value for `low`"]);
}

#[test]
fn named_arguments_to_a_length_go_to_their_parameters() {
    let source = shop(
        "fn count(): Int = {\n let code: String where Length(high: 3, low: 1) = \"abcdef\"\n code.length()\n }",
    );

    assert_error(
        &source,
        "`code` starts as `\"abcdef\"`, which breaks `Length(low: 1, high: 3)`",
    );
}

#[test]
fn named_arguments_on_a_field_go_to_their_parameters() {
    let source = shop(
        "value Stock { count: Int where Between(high: 9, low: 1) }\n\
         fn full(): Stock = Stock { count: 5 }\n\
         fn over(): Stock = Stock { count: 12 }",
    );

    assert_eq!(
        errors(&source),
        vec!["`Stock` is given `12` for `count`, which breaks `Between(low: 1, high: 9)`"]
    );
}
