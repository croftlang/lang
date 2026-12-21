//! Arguments matched to parameters: each mistake in a call is reported once,
//! however many arguments repeat it.

use super::{dungeon, errors};

/// The errors checking `source` reports, each with its line and column.
fn placed_errors(source: &str) -> Vec<(u32, u32, String)> {
    let file = croft_syntax::parse(source, croft_syntax::SourceId(0)).expect("valid syntax");

    let Err(errors) = crate::check(vec![file], None) else {
        return Vec::new();
    };

    errors
        .into_iter()
        .map(|error| (error.span.line, error.span.column, error.message))
        .collect()
}

#[test]
fn reports_too_many_arguments_once_at_the_first_extra_one() {
    let source = "module shipping\n\
                  fn weigh(kilos: Int): Int { kilos }\n\
                  fn total(): Int { weigh(1, 2, 3, 4) }\n\
                  ";

    assert_eq!(
        placed_errors(source),
        [(3, 28, "`weigh` takes 1 argument, not 4".to_string())]
    );
}

#[test]
fn counts_parameters_in_the_too_many_arguments_message() {
    let two =
        dungeon("fn span(from: Int, to: Int): Int { to - from }\nfn f(): Int { span(1, 2, 3) }");
    assert_eq!(errors(&two), ["`span` takes 2 arguments, not 3"]);

    let none = dungeon("fn width(): Int { 3 }\nfn f(): Int { width(1, 2) }");
    assert_eq!(errors(&none), ["`width` takes no arguments, not 2"]);
}

#[test]
fn still_checks_the_extra_arguments() {
    let source = dungeon("fn width(): Int { 3 }\nfn f(): Int { width(missing) }");

    assert_eq!(
        errors(&source),
        [
            "`width` takes no arguments, not 1",
            "can't find `missing` here"
        ]
    );
}

#[test]
fn reports_a_parameter_given_again_and_again_once() {
    let source = dungeon(
        "fn weigh(kilos: Int): Int { kilos }\nfn f(): Int { weigh(kilos: 1, kilos: 2, kilos: 3) }",
    );

    assert_eq!(errors(&source), ["`kilos` is given more than once"]);
}

#[test]
fn reports_a_field_given_again_and_again_once() {
    let source = dungeon("fn f(): Position { Position { x: 1, x: 2, x: 3, y: 4 } }");

    assert_eq!(errors(&source), ["`x` is given more than once"]);
}

/// A call with some arguments named and some not, in either order.
fn mixed_call(call: &str) -> Vec<(u32, u32, String)> {
    let source = format!(
        "module shipping\n\
         enum Pay {{\n Coins(count: Int, extra: Int)\n Free\n }}\n\
         fn add(a: Int, b: Int): Int {{ a + b }}\n\
         fn paid(): Pay {{ {call} }}\n\
         fn sum(): Int {{ add(1, 2) + add(b: 2, a: 1) }}\n\
         "
    );

    placed_errors(&source)
}

#[test]
fn a_named_argument_after_a_positional_one_is_an_error() {
    let errors = mixed_call("{\n let total = add(2, b: 3)\n Pay.Free\n }");

    assert_eq!(
        errors,
        [(
            8,
            21,
            "name every argument to `add` or none of them: `add(a: 2, b: 3)`".to_string()
        )]
    );
}

#[test]
fn a_positional_argument_after_a_named_one_is_an_error() {
    let errors = mixed_call("Pay.Coins(count: 1, 2)");

    assert_eq!(
        errors,
        [(
            7,
            38,
            "name every argument to `Pay.Coins` or none of them: `Pay.Coins(count: 1, extra: 2)`"
                .to_string()
        )]
    );
}

#[test]
fn a_mix_that_doesnt_fit_the_parameters_shows_no_call() {
    let errors = mixed_call("Pay.Coins(count: 1, 2, 3)");

    assert_eq!(
        errors,
        [(
            7,
            38,
            "name every argument to `Pay.Coins` or none of them".to_string()
        )]
    );
}

#[test]
fn arguments_all_named_or_all_by_place_are_accepted() {
    let errors = mixed_call("Pay.Coins(extra: 2, count: 1)");

    assert_eq!(errors, []);
}

/// A bare name is named as itself beside other named arguments, and
/// positional on its own. Struct literals and copies take it anywhere.
#[test]
fn reads_a_bare_name_as_named_only_beside_named_arguments() {
    let source = dungeon(
        "fn place(column: Int, row: Int): Int { column * 10 + row }\n\
         fn shift(row: Int): Int { row }\n\
         fn here(column: Int): Int { place(column, row: 0) }\n\
         fn there(row: Int): Int { shift(row) }\n\
         fn moved(x: Int, y: Int): Position {\n  let at = Position { x, y }\n  { ..at, y }\n}",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

