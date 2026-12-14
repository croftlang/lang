//! An `Int` where a `Float` is expected: the message says to write
//! `.to_float()` after it, quoting the value as written when it's short.

use super::{assert_error, errors};

/// A context with a value that has an `Int` field, and `extra` in it.
fn drawing(extra: &str) -> String {
    format!(
        "context Drawing {{\n\
         value Size {{\n\
             width: Int\n\
             height: Int\n\
         }}\n\
         fn count(): Int = 3\n\
         {extra}\n}}"
    )
}

#[test]
fn an_int_name_gets_a_hint_that_quotes_it() {
    let source = drawing("fn scaled(n: Int): Float = n");

    assert_error(
        &source,
        "expected `Float`, found `Int`: write `n.to_float()` to use it as a `Float`",
    );
}

#[test]
fn an_int_field_gets_a_hint_that_quotes_it() {
    let source = drawing("fn wide(size: Size): Float = size.width");

    assert_error(
        &source,
        "expected `Float`, found `Int`: write `size.width.to_float()` to use it as a `Float`",
    );
}

#[test]
fn an_int_call_gets_a_hint_that_quotes_it() {
    let source = drawing("fn total(): Float = count()");

    assert_error(
        &source,
        "expected `Float`, found `Int`: write `count().to_float()` to use it as a `Float`",
    );
}

#[test]
fn a_sum_of_ints_is_quoted_in_brackets() {
    let source = drawing("fn area(size: Size): Float = size.width + size.height");

    assert_error(
        &source,
        "expected `Float`, found `Int`: write `(size.width + size.height).to_float()` to use it as a `Float`",
    );
}

#[test]
fn a_long_int_expression_gets_a_hint_without_a_quote() {
    let source =
        drawing("fn border(size: Size): Float = size.width * 2 + size.height * 2 + count()");

    assert_error(
        &source,
        "expected `Float`, found `Int`: add `.to_float()` to it to use it as a `Float`",
    );
}

#[test]
fn other_mismatches_get_no_hint() {
    let source = drawing(
        "fn whole(x: Float): Int = x\n\
         fn named(n: Int): String = n",
    );

    assert_eq!(
        errors(&source),
        vec![
            "expected `Int`, found `Float`".to_string(),
            "expected `String`, found `Int`".to_string(),
        ]
    );
}
