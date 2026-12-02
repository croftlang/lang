//! The error side of a written `Result` is an error type.

use super::{assert_error, dungeon, errors};

/// The message for a `Result` whose error side is `found`.
fn not_an_error(found: &str) -> String {
    format!("`{found}` isn't an error, so it can't be the error side of a `Result`")
}

#[test]
fn reports_a_result_whose_error_side_is_not_an_error() {
    assert_error(
        &dungeon("fn count(mg: Int): Result<Int, Int> = mg"),
        &not_an_error("Int"),
    );

    assert_error(
        &dungeon("value Door { held: Result<Int, String> }"),
        &not_an_error("String"),
    );

    assert_error(
        &dungeon("fn count(all: List<Result<Int, Position>>): Int = 1"),
        &not_an_error("Position"),
    );

    assert_error(
        &dungeon("port Clock {\n fn now(): Result<Int, List<Int>>\n}"),
        &not_an_error("List<Int>"),
    );

    assert_error(
        &dungeon("service Look { fn run(): Result<Unit, Bool> = Ok(Unit) }"),
        &not_an_error("Bool"),
    );

    assert_error(
        &dungeon("fn count(mg: Int): Int = {\n let held: Result<Int, Int> = mg\n mg\n}"),
        &not_an_error("Int"),
    );
}

#[test]
fn reports_a_type_argument_that_makes_a_result_fail_with_a_value() {
    let source = dungeon(
        "value Held<E> { held: Result<Int, E> }\n\
         fn count(mg: Int): Int = {\n let held: Held<Int> = Held { held: mg }\n mg\n}",
    );

    assert_eq!(errors(&source), vec![not_an_error("Int")]);
}

#[test]
fn accepts_errors_enums_of_errors_and_error_sets_as_the_error_side() {
    let source = dungeon(
        "error Locked\n\
         enum DoorError {\n include Locked\n include Room.Error\n }\n\
         fn open(id: RoomId): Result<Int, Locked> = 1\n\
         fn shut(id: RoomId): Result<Int, DoorError> = 1\n\
         fn find(id: RoomId): Result<Int, Room.Error> = 1\n\
         repository Rooms for Room {\n fn find(id: RoomId): Result<Option<Room>, StorageError>\n}",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn leaves_a_type_parameter_on_the_error_side_alone() {
    let source = dungeon(
        "error Locked\n\
         fn wrap<T, E>(item: T): Result<T, E> = item\n\
         fn count(mg: Int): Int = {\n let held: Result<Int, Locked> = wrap(mg)\n mg\n}",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}
