//! What `croft check` knows of a `let` that's never `set`: the values its
//! value can be, such as the `Range` on the result of the function or port
//! operation it's given, as code generation knows them. A `match` on it then
//! needs no `_` when every number has an arm, and `%` on it is known.

use super::{assert_error, errors};

/// A context with a port whose `frames` gives back 1 to 4, a function whose
/// result has the same `Range`, and `extra`.
fn screen(extra: &str) -> String {
    format!(
        "context Screen {{\n\
         port Display {{\n fn frames(): Int where Range(1, 4)\n fn wide(): Int\n}}\n\
         fn steps(seed: Int): Int where Range(1, 4) = seed % 4 + 1\n\
         {extra}\n}}"
    )
}

/// A service operation `run` that calls `Display` with `body` as its lines.
fn run(body: &str) -> String {
    screen(&format!(
        "service Draw {{ fn run(): Int {{\n calls {{ Display }}\n}} = {{\n{body}\n}} }}"
    ))
}

#[test]
fn a_let_given_a_port_operation_takes_its_range() {
    let body = "let frames = Display.frames()\n\
                match frames {\n1 -> 10\n2 -> 20\n3 -> 30\n4 -> 40\n}";

    assert_eq!(errors(&run(body)), Vec::<String>::new());
}

#[test]
fn a_let_given_a_function_takes_its_range() {
    let source = screen(
        "fn label(seed: Int): Int = {\n let steps = steps(seed)\n match steps {\n1 -> 10\n2 -> 20\n3 -> 30\n4 -> 40\n}\n}",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn a_call_matched_straight_away_has_its_range() {
    let body = "match Display.frames() {\n1 -> 10\n2 -> 20\n3 -> 30\n4 -> 40\n}";

    assert_eq!(errors(&run(body)), Vec::<String>::new());
}

#[test]
fn a_remainder_of_a_let_given_a_port_operation_is_known() {
    let body = "let frames = Display.frames()\n\
                match frames % 4 {\n0 -> 10\n1 -> 20\n2 -> 30\n3 -> 40\n}";

    assert_eq!(errors(&run(body)), Vec::<String>::new());
}

#[test]
fn arithmetic_on_a_let_given_a_port_operation_is_known() {
    let body = "let frames = Display.frames()\n\
                match frames + 1 {\n2 -> 10\n3 -> 20\n4 -> 30\n5 -> 40\n}";

    assert_eq!(errors(&run(body)), Vec::<String>::new());
}

#[test]
fn reports_a_number_the_let_never_is() {
    let body = "let frames = Display.frames()\n\
                match frames {\n1 -> 10\n2 -> 20\n5 -> 50\n_ -> 0\n}";

    assert_error(
        &run(body),
        "`frames` is only ever 1 to 4, so `5` never matches",
    );
}

#[test]
fn names_the_numbers_a_let_leaves_out() {
    let body = "let frames = Display.frames()\nmatch frames {\n1 -> 10\n2 -> 20\n}";

    assert_error(&run(body), "this match doesn't handle `3`, `4`");
}

#[test]
fn a_let_that_is_set_takes_no_range_from_its_value() {
    let body = "let frames = Display.frames()\n\
                set frames = frames + 10\n\
                match frames {\n1 -> 10\n2 -> 20\n3 -> 30\n4 -> 40\n}";

    assert_error(
        &run(body),
        "this match doesn't handle every number: add a `_` arm for the rest",
    );
}

#[test]
fn a_let_given_an_operation_with_no_range_has_none() {
    let body = "let wide = Display.wide()\nmatch wide {\n1 -> 10\n2 -> 20\n}";

    assert_error(
        &run(body),
        "this match doesn't handle every number: add a `_` arm for the rest",
    );
}

#[test]
fn a_let_keeps_to_its_own_range_too() {
    let body = "let frames: Int where Range(2, 9) = Display.frames()\n\
                match frames {\n2 -> 20\n3 -> 30\n4 -> 40\n}";

    assert_eq!(errors(&run(body)), Vec::<String>::new());
}
