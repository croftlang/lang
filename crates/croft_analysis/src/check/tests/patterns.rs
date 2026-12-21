//! Patterns inside `Ok(...)`, `Err(...)`, `Some(...)` and a variant's
//! brackets: a variant to match, with its own fields, or a name to bind.

use super::{assert_error, errors};

/// A context with errors, an enum of them and enums with fields, with
/// `extra` added.
fn shop(extra: &str) -> String {
    format!(
        "module shop\n\
         import {{ FileError }} from std.files\n\
         error Locked {{}}\n\
         error Blocked {{ reason: String & Length(0, 32), at: Int }}\n\
         error DoorError {{\n ..Locked\n ..Blocked\n }}\n\
         enum Coin {{ Gold(amount: Int), Copper }}\n\
         enum Purse {{ Holds(coin: Coin), Empty }}\n\
         fn open(): Result<Int, FileError> {{ Err(FileError.NotFound) }}\n\
         fn door(): Result<Int, DoorError> {{ Err(Locked) }}\n\
         {extra}\n"
    )
}

/// A function `count` giving back an `Int` from a `match` on `subject`
/// with `arms`, one per line.
fn count(subject: &str, arms: &[&str]) -> String {
    shop(&format!(
        "fn count(): Int {{\n  match {subject} {{\n  {}\n  }}\n}}",
        arms.join("\n")
    ))
}

#[test]
fn accepts_the_shop() {
    assert_eq!(errors(&shop("")), Vec::<String>::new());
}

#[test]
fn names_one_error_inside_err_and_binds_the_rest() {
    for error in [
        "NotFound",
        "FileError.NotFound",
        "std.files.FileError.NotFound",
    ] {
        let arms = [
            "Ok(n) -> n",
            &format!("Err({error}) -> 2"),
            "Err(other) -> 3",
        ];

        assert_eq!(errors(&count("open()", &arms)), Vec::<String>::new());
    }
}

#[test]
fn binds_the_fields_of_the_error_it_names() {
    let arms = [
        "Ok(n) -> n",
        "Err(Blocked(reason, at)) -> at + reason.length()",
        "Err(DoorError.Locked) -> 0",
    ];

    assert_eq!(errors(&count("door()", &arms)), Vec::<String>::new());

    let arms = [
        "Ok(n) -> n",
        "Err(Blocked(reason, at)) -> reason",
        "Err(Locked) -> 0",
    ];

    assert_error(&count("door()", &arms), "expected `Int`, found `String`");
}

#[test]
fn takes_patterns_inside_some_and_inside_a_variants_fields() {
    let arms = [
        "Some(Holds(Gold(amount))) -> amount",
        "Some(Holds(Coin.Copper)) -> 1",
        "Some(Empty) -> 0",
        "None -> 9",
    ];

    let source = shop(&format!(
        "fn count(purse: Option<Purse>): Int {{\n  match purse {{\n  {}\n  }}\n}}",
        arms.join("\n")
    ));

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn needs_every_error_named_when_nothing_binds_the_rest() {
    let arms = [
        "Ok(n) -> n",
        "Err(NotFound) -> 1",
        "Err(NoRoom) -> 2",
        "Err(Unreadable) -> 3",
    ];

    assert_eq!(errors(&count("open()", &arms)), Vec::<String>::new());

    assert_error(
        &count("open()", &["Ok(n) -> n", "Err(NotFound) -> 2"]),
        "this match doesn't handle `Err(NoRoom)`, `Err(Unreadable)`",
    );

    assert_error(
        &count("open()", &["Err(NotFound) -> 2", "Err(other) -> 3"]),
        "this match doesn't handle `Ok`",
    );

    let source = shop(
        "fn count(purse: Purse): Int {\n  match purse {\n   Holds(Gold(amount)) -> amount\n   Empty -> 0\n  }\n}",
    );

    assert_error(&source, "this match doesn't handle `Holds(Copper)`");
}

#[test]
fn reports_an_arm_that_an_arm_above_already_handles() {
    assert_error(
        &count(
            "open()",
            &[
                "Ok(n) -> n",
                "Err(NotFound) -> 2",
                "Err(NotFound) -> 3",
                "Err(other) -> 4",
            ],
        ),
        "`Err(NotFound)` is handled more than once",
    );

    assert_error(
        &count(
            "open()",
            &["Ok(n) -> n", "Err(other) -> 3", "Err(NotFound) -> 2"],
        ),
        "`Err(NotFound)` is handled more than once",
    );

    assert_error(
        &count(
            "open()",
            &["Ok(n) -> n", "Err(first) -> 3", "Err(second) -> 2"],
        ),
        "`Err` is handled more than once",
    );

    let arms = [
        "Ok(n) -> n",
        "Err(NotFound) -> 1",
        "Err(NoRoom) -> 2",
        "Err(Unreadable) -> 3",
        "Err(other) -> 4",
    ];

    assert_error(&count("open()", &arms), "`Err` is handled more than once");
}

#[test]
fn reports_a_variant_the_type_inside_does_not_have() {
    assert_error(
        &count(
            "open()",
            &["Ok(n) -> n", "Err(NotFond) -> 2", "Err(other) -> 3"],
        ),
        "`FileError` has no variant `NotFond`",
    );

    assert_error(
        &count(
            "open()",
            &["Ok(n) -> n", "Err(FileError.Gone) -> 2", "Err(other) -> 3"],
        ),
        "`FileError` has no variant `Gone`",
    );

    let source = shop(
        "fn count(found: Option<Int>): Int {\n  match found {\n   Some(Coin.Gold) -> 1\n   Some(n) -> n\n   None -> 0\n  }\n}",
    );

    assert_error(&source, "`Int` has no variant `Gold`");
}

#[test]
fn reports_a_nested_pattern_that_names_the_wrong_number_of_fields() {
    assert_error(
        &count(
            "door()",
            &["Ok(n) -> n", "Err(Blocked(reason)) -> 2", "Err(other) -> 3"],
        ),
        "`Blocked` has 2 fields, but the pattern names 1",
    );
}

#[test]
fn takes_patterns_at_any_depth() {
    let arms = [
        "Some(Ok(Gold(amount))) -> amount",
        "Some(Ok(Copper)) -> 1",
        "Some(Err(Locked)) -> 2",
        "Some(Err(Blocked(reason, at))) -> at",
        "None -> 0",
    ];

    let deep = |arms: &[&str]| {
        shop(&format!(
            "fn count(found: Option<Result<Coin, DoorError>>): Int {{\n  match found {{\n  {}\n  }}\n}}",
            arms.join("\n")
        ))
    };

    assert_eq!(errors(&deep(&arms)), Vec::<String>::new());

    assert_error(
        &deep(&[arms[0], arms[2], arms[3], arms[4]]),
        "this match doesn't handle `Some(Ok(Copper))`",
    );

    assert_error(
        &deep(&[
            arms[0],
            "Some(Ok(Gold(n))) -> n",
            arms[1],
            arms[2],
            arms[3],
            arms[4],
        ]),
        "`Some(Ok(Gold))` is handled more than once",
    );

    assert_error(
        &deep(&[
            "Some(Ok(Gold(amount))) -> amount",
            "Some(other) -> 1",
            "Some(Err(Locked)) -> 2",
            "None -> 0",
        ]),
        "`Some(Err(Locked))` is handled more than once",
    );

    let source = shop(
        "fn count(found: Result<Option<Int>, Locked>): Int {\n  match found {\n   Ok(Some(n)) -> n\n   Err(e) -> 0\n  }\n}",
    );

    assert_error(&source, "this match doesn't handle `Ok(None)`");
}

#[test]
fn names_a_variant_inside_an_errors_field() {
    let wrapped = |arms: &[&str]| {
        shop(&format!(
            "error Wrapped {{ inner: DoorError }}\n\
             fn count(found: Result<Int, Wrapped>): Int {{\n  match found {{\n  {}\n  }}\n}}",
            arms.join("\n")
        ))
    };

    let arms = [
        "Ok(n) -> n",
        "Err(Wrapped(DoorError.Locked)) -> 1",
        "Err(Wrapped(Blocked(reason, at))) -> at",
    ];

    assert_eq!(errors(&wrapped(&arms)), Vec::<String>::new());

    assert_error(
        &wrapped(&["Ok(n) -> n", "Err(Wrapped(Locked)) -> 1"]),
        "this match doesn't handle `Err(Wrapped(Blocked))`",
    );
}
