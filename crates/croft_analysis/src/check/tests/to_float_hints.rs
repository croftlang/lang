//! An `Int` where a `Float` is expected: the message says to write
//! `.to_float()` after it, or after each `Int` inside a sum, quoting the
//! suggestion when it's short.

use super::{assert_error, errors};

/// A context with a value that has an `Int` field, and `extra` in it.
fn drawing(extra: &str) -> String {
    format!(
        "module drawing\n\
         struct Size {{\n\
             width: Int\n\
             height: Int\n\
         }}\n\
         fn count(): Int {{ 3 }}\n\
         {extra}\n"
    )
}

#[test]
fn an_int_name_gets_a_hint_that_quotes_it() {
    let source = drawing("fn scaled(n: Int): Float { n }");

    assert_error(
        &source,
        "expected `Float`, found `Int`: write `n.to_float()` to use it as a `Float`",
    );
}

#[test]
fn an_int_field_gets_a_hint_that_quotes_it() {
    let source = drawing("fn wide(size: Size): Float { size.width }");

    assert_error(
        &source,
        "expected `Float`, found `Int`: write `size.width.to_float()` to use it as a `Float`",
    );
}

#[test]
fn an_int_call_gets_a_hint_that_quotes_it() {
    let source = drawing("fn total(): Float { count() }");

    assert_error(
        &source,
        "expected `Float`, found `Int`: write `count().to_float()` to use it as a `Float`",
    );
}

#[test]
fn a_division_converts_the_int_before_dividing() {
    let source = drawing("fn divided(n: Int): Float { n / 4 }");

    assert_error(
        &source,
        "expected `Float`, found `Int`: write `n.to_float() / 4` to use it as a `Float`",
    );
}

#[test]
fn a_sum_converts_each_int_in_it() {
    let source = drawing("fn total(a: Int, b: Int): Float { a + b }");

    assert_error(
        &source,
        "expected `Float`, found `Int`: write `a.to_float() + b.to_float()` to use it as a `Float`",
    );
}

#[test]
fn a_sum_leaves_the_numbers_written_out_as_they_are() {
    let source = drawing("fn total(a: Int, b: Int): Float { a * 2 + b }");

    assert_error(
        &source,
        "expected `Float`, found `Int`: write `a.to_float() * 2 + b.to_float()` to use it as a `Float`",
    );
}

#[test]
fn a_sum_keeps_the_brackets_it_needs() {
    let source = drawing(
        "fn scaled(a: Int, b: Int): Float { a * (b + 1) }\n\
         fn turned(a: Int): Float { -(a - 1) }",
    );

    assert_eq!(
        errors(&source),
        vec![
            "expected `Float`, found `Int`: write `a.to_float() * (b.to_float() + 1)` to use it as a `Float`"
                .to_string(),
            "expected `Float`, found `Int`: write `-(a.to_float() - 1)` to use it as a `Float`"
                .to_string(),
        ]
    );
}

#[test]
fn a_remainder_is_converted_as_one_value() {
    // `%` keeps to whole numbers, as it does where a `Decimal` is expected.
    let source = drawing("fn left(a: Int, b: Int): Float { a % b + 1 }");

    assert_error(
        &source,
        "expected `Float`, found `Int`: write `(a % b).to_float() + 1` to use it as a `Float`",
    );
}

#[test]
fn a_bit_operator_is_converted_as_one_value() {
    let source = drawing("fn masked(a: Int): Float { a & 3 }");

    assert_error(
        &source,
        "expected `Float`, found `Int`: write `(a & 3).to_float()` to use it as a `Float`",
    );
}

#[test]
fn a_long_int_value_gets_a_hint_without_a_quote() {
    let source = drawing(
        "fn measured(size: Size): Int { size.width }\n\
         fn wide(): Float { measured(Size { width: 100, height: 20 }) }",
    );

    assert_error(
        &source,
        "expected `Float`, found `Int`: add `.to_float()` to it to use it as a `Float`",
    );
}

#[test]
fn a_sum_of_fields_converts_each_field() {
    let source = drawing("fn area(size: Size): Float { size.width + size.height }");

    assert_error(
        &source,
        "expected `Float`, found `Int`: write `size.width.to_float() + size.height.to_float()` to use it as a `Float`",
    );
}

#[test]
fn a_long_sum_gets_a_hint_without_a_quote() {
    let source =
        drawing("fn border(size: Size): Float { size.width * 2 + size.height * 2 + count() }");

    assert_error(
        &source,
        "expected `Float`, found `Int`: add `.to_float()` to each `Int` in it to use it as a `Float`",
    );
}

#[test]
fn each_quoted_suggestion_checks() {
    let source = drawing(
        "fn divided(n: Int): Float { n.to_float() / 4 }\n\
         fn total(a: Int, b: Int): Float { a.to_float() * 2 + b.to_float() }\n\
         fn scaled(a: Int, b: Int): Float { a.to_float() * (b.to_float() + 1) }\n\
         fn turned(a: Int): Float { -(a.to_float() - 1) }\n\
         fn left(a: Int, b: Int): Float { (a % b).to_float() + 1 }\n\
         fn area(size: Size): Float { size.width.to_float() + size.height.to_float() }",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn other_mismatches_get_no_hint() {
    let source = drawing(
        "fn whole(x: Float): Int { x }\n\
         fn named(n: Int): String { n }",
    );

    assert_eq!(
        errors(&source),
        vec![
            "expected `Int`, found `Float`".to_string(),
            "expected `String`, found `Int`".to_string(),
        ]
    );
}
