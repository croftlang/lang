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
    let source = "context Shipping {\n\
                  fn weigh(kilos: Int): Int = kilos\n\
                  fn total(): Int = weigh(1, 2, 3, 4)\n\
                  }";

    assert_eq!(
        placed_errors(source),
        [(3, 28, "`weigh` takes 1 argument, not 4".to_string())]
    );
}

#[test]
fn counts_parameters_in_the_too_many_arguments_message() {
    let two = dungeon("fn span(from: Int, to: Int): Int = to - from\nfn f(): Int = span(1, 2, 3)");
    assert_eq!(errors(&two), ["`span` takes 2 arguments, not 3"]);

    let none = dungeon("fn width(): Int = 3\nfn f(): Int = width(1, 2)");
    assert_eq!(errors(&none), ["`width` takes no arguments, not 2"]);
}

#[test]
fn still_checks_the_extra_arguments() {
    let source = dungeon("fn width(): Int = 3\nfn f(): Int = width(missing)");

    assert_eq!(
        errors(&source),
        [
            "`width` takes no arguments, not 1",
            "can't find `missing` here"
        ]
    );
}

#[test]
fn reports_unnamed_arguments_to_a_command_once() {
    let source = dungeon(
        "aggregate Room {\n id: RoomId\n hits: Int\n command Heal(amount: Int) = {\n set hits = hits + amount\n }\n}\n\
         fn f(room: Room): Result<Room, Room.Error> = issue Heal(1, 2, 3) on room",
    );

    assert_eq!(
        errors(&source),
        [
            "arguments to `Heal` are always named: `name: value`",
            "`Heal` takes 1 argument, not 3"
        ]
    );
}

#[test]
fn reports_a_parameter_given_again_and_again_once() {
    let source = dungeon(
        "fn weigh(kilos: Int): Int = kilos\nfn f(): Int = weigh(kilos: 1, kilos: 2, kilos: 3)",
    );

    assert_eq!(errors(&source), ["`kilos` is given more than once"]);
}

#[test]
fn reports_a_field_given_again_and_again_once() {
    let source = dungeon("fn f(): Position = Position { x: 1, x: 2, x: 3, y: 4 }");

    assert_eq!(errors(&source), ["`x` is given more than once"]);
}
