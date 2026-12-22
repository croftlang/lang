//! The error side of a written `Result` is an error type, declared with
//! `error`.

use super::{assert_error, dungeon, errors};

/// The message for a `Result` whose error side is `found`.
fn not_an_error(found: &str) -> String {
    format!(
        "`{found}` isn't an error, so it can't be the error side of a `Result`: declare one \
         with `error`, as in `error Failed {{ reason: String & Length(0, 32) }}`"
    )
}

#[test]
fn reports_a_result_whose_error_side_is_not_an_error() {
    assert_error(
        &dungeon("fn count(mg: Int): Result<Int, Int> { mg }"),
        &not_an_error("Int"),
    );

    assert_error(
        &dungeon("struct Door { held: Result<Int, String> }"),
        &not_an_error("String"),
    );

    assert_error(
        &dungeon("struct Spot { x: Int }\nfn count(all: List<Result<Int, Spot>>): Int { 1 }"),
        "`Spot` is a struct, so it can't be the error side of a `Result`: declare it with \
         `error` instead, as in `error Spot { ... }`",
    );

    assert_error(
        &dungeon("enum Door { Shut, Stuck }\nfn open(): Result<Int, Door> { Ok(1) }"),
        "`Door` is an enum, so it can't be the error side of a `Result`: declare it with \
         `error` instead, as in `error Door { ... }`",
    );

    assert_error(
        &dungeon("@port\nfn now(): Result<Int, List<Int>>"),
        &not_an_error("List<Int>"),
    );

    assert_error(
        &dungeon(" fn run(): Result<Unit, Bool> { Ok(Unit) } "),
        &not_an_error("Bool"),
    );

    assert_error(
        &dungeon("fn count(mg: Int): Int {\n let held: Result<Int, Int> = mg\n mg\n}"),
        &not_an_error("Int"),
    );
}

#[test]
fn reports_a_type_argument_that_makes_a_result_fail_with_a_value() {
    let source = dungeon(
        "struct Held<E> { held: Result<Int, E> }\n\
         fn count(mg: Int): Int {\n let held: Held<Int> = Held { held: mg }\n mg\n}",
    );

    assert_eq!(errors(&source), vec![not_an_error("Int")]);
}

#[test]
fn accepts_errors_and_enums_of_errors_as_the_error_side() {
    let source = dungeon(
        "error Locked\n\
         error Flooded\n\
         error DoorError {\n ..Locked\n ..Flooded\n }\n\
         fn open(id: RoomId): Result<Int, Locked> { 1 }\n\
         fn shut(id: RoomId): Result<Int, DoorError> { 1 }",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn leaves_a_type_parameter_on_the_error_side_alone() {
    let source = dungeon(
        "error Locked\n\
         fn wrap<T, E>(item: T): Result<T, E> { item }\n\
         fn count(mg: Int): Int {\n let held: Result<Int, Locked> = wrap(mg)\n mg\n}",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}
