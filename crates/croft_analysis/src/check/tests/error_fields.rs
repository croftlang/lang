//! Reading an error's fields with `.`: one error has its own fields, but an
//! enum of errors can be any of them, so it's matched first.

use super::{assert_error, dungeon, errors};

/// A context with errors of its own, an enum of the room's errors, and an
/// enum of both.
fn doors(extra: &str) -> String {
    dungeon(&format!(
        "error EnemyMissing {{ enemy: Int, at: Int }}\n\
         error Locked {{ at: Int }}\n\
         error Gone {{}}\n\
         error RoomError {{\n ..EnemyMissing\n ..Locked\n ..Gone\n }}\n\
         error Blocked {{ reason: String & Length(0, 32), at: Int }}\n\
         error DoorError {{\n ..RoomError\n ..Blocked\n }}\n\
         {extra}"
    ))
}

#[test]
fn reads_the_fields_of_one_error() {
    let source = doors(
        "fn a(error: Blocked): Int { error.at }\n\
         fn b(error: EnemyMissing): Int { error.enemy }\n\
         fn c(): String { Blocked { reason: \"door\", at: 7 }.reason }\n\
         fn d(error: Blocked): Blocked { { ..error, at: 8 } }",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn says_to_match_an_enum_of_errors_before_reading_a_field() {
    assert_error(
        &doors("fn a(error: DoorError): Int { error.at }"),
        "`DoorError` can be any of its errors, so `at` isn't known to be there; \
         `match` on it first and read `at` in an arm, such as `EnemyMissing(enemy, at) -> at`",
    );

    assert_error(
        &doors("fn a(error: RoomError): Int { error.at }"),
        "`RoomError` can be any of its errors, so `at` isn't known to be there; \
         `match` on it first and read `at` in an arm, such as `EnemyMissing(enemy, at) -> at`",
    );

    assert_error(
        &doors("fn a(error: DoorError): String { error.reason }"),
        "`DoorError` can be any of its errors, so `reason` isn't known to be there; \
         `match` on it first and read `reason` in an arm, such as `Blocked(reason, at) -> reason`",
    );
}

#[test]
fn says_to_match_an_enum_before_reading_a_variant_field() {
    assert_error(
        &dungeon(
            "enum Treasure {\n Coins(count: Int)\n Flask\n }\n\
             fn a(treasure: Treasure): Int { treasure.count }",
        ),
        "`Treasure` can be any of its variants, so `count` isn't known to be there; \
         `match` on it first and read `count` in an arm, such as `Coins(count) -> count`",
    );
}

#[test]
fn reports_a_field_no_error_of_an_enum_has() {
    assert_error(
        &doors("fn a(error: DoorError): Int { error.width }"),
        "`DoorError` has no field `width`",
    );
}

#[test]
fn says_to_match_an_enum_of_errors_before_changing_a_field() {
    assert_error(
        &doors("fn a(error: DoorError): DoorError { { ..error, at: 8 } }"),
        "`DoorError` can be any of its errors, so `at` isn't known to be there; \
         `match` on it first and make it again in an arm, \
         such as `EnemyMissing(enemy, at) -> EnemyMissing { enemy, at }`",
    );
}

#[test]
fn works_out_a_known_error_field() {
    assert_error(
        &doors(
            "fn near(at: Int & Range(0, 5)): Int { at }\n\
             fn a(): Int { near(Blocked { reason: \"door\", at: 7 }.at) }",
        ),
        "`near` is given `7` for `at`, which breaks `Range(0, 5)`",
    );
}
