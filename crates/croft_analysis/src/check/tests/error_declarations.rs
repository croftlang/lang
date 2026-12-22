//! Errors are declared with `error`: with fields, with none, or with
//! variants and the errors each `..` takes in. Only an error can be a
//! `Result`'s error side, and enums and errors each take in their own kind.

use super::{assert_error, dungeon, errors};

#[test]
fn makes_reads_copies_and_matches_an_error() {
    let source = dungeon(
        "error Overbooked { requested: Int }\n\
         error Closed\n\
         error FerryError {\n  Cancelled\n  NoSailing(route: Int)\n  ..Overbooked\n  ..Closed\n}\n\
         fn book(seats: Int): Result<Int, Overbooked> {\n  if seats > 4 {\n    Err(Overbooked { requested: seats })\n  }\n  Ok(seats)\n}\n\
         fn more(error: Overbooked): Overbooked { { ..error, requested: error.requested + 1 } }\n\
         fn trip(seats: Int): Result<Int, FerryError> {\n  let booked = book(seats)?\n  Ok(booked)\n}\n\
         fn say(seats: Int): Int {\n  match trip(seats) {\n    Ok(n) -> n\n    Err(Overbooked { requested }) -> requested\n    Err(NoSailing(route)) -> route\n    Err(Cancelled) -> 0\n    Err(Closed) -> 1\n  }\n}\n\
         fn said(seats: Int): Int {\n  match book(seats) {\n    Ok(n) -> n\n    Err(Overbooked { .. }) -> 0\n  }\n}\n\
         fn bare(seats: Int): Int {\n  match book(seats) {\n    Ok(n) -> n\n    Err(Overbooked) -> 0\n  }\n}",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn says_a_struct_or_an_enum_is_declared_with_error() {
    assert_error(
        &dungeon(
            "struct Failed { code: Int }\nfn f(): Result<Int, Failed> { Err(Failed { code: 1 }) }",
        ),
        "`Failed` is a struct, so it can't be the error side of a `Result`: declare it with \
         `error` instead, as in `error Failed { ... }`",
    );

    assert_error(
        &dungeon("enum Door { Shut }\nfn f(): Result<Int, Door> { Err(Shut) }"),
        "`Door` is an enum, so it can't be the error side of a `Result`: declare it with \
         `error` instead, as in `error Door { ... }`",
    );
}

#[test]
fn takes_in_only_its_own_kind_with_spreads() {
    assert_error(
        &dungeon("error Closed\nenum Shape {\n  Dot\n  ..Closed\n}"),
        "`Closed` is an error, so the enum `Shape` can't take it in with `..`: an enum takes \
         in other enums, so declare `Shape` with `error` if it's one",
    );

    assert_error(
        &dungeon("enum Shape {\n  Dot\n}\nerror Trouble {\n  ..Shape\n}"),
        "`Shape` is an enum, so the error `Trouble` can't take it in with `..`: an error takes \
         in other errors, so declare `Shape` with `error` if it's one",
    );

    assert_eq!(
        errors(&dungeon(
            "enum Shape {\n  Dot\n}\nenum Drawing {\n  Line\n  ..Shape\n}"
        )),
        Vec::<String>::new()
    );
}

#[test]
fn lets_an_error_hold_another_directly() {
    let source = dungeon(
        "error Locked { door: Int }\n\
         error Blocked { inner: Locked, note: Int }\n\
         fn f(): Result<Int, Blocked> { Err(Blocked { inner: Locked { door: 2 }, note: 3 }) }\n\
         fn g(): Int {\n  match f() {\n    Ok(n) -> n\n    Err(Blocked { inner: Locked { door }, note }) -> door + note\n  }\n}",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

/// An item's constraint fails with an error only on a parameter's list.
#[test]
fn says_an_item_error_goes_on_a_parameter() {
    assert_error(
        &dungeon(
            "error Odd\n@constraint\nfn Even(n: Int): Bool { n % 2 == 0 }\n\
             struct Doses { all: List<Int & Even or Odd> & Length(0, 4) }",
        ),
        "only a parameter's list can fail with `or Odd` when an item breaks `Even`, since a \
         call is what fails",
    );

    assert_eq!(
        errors(&dungeon(
            "error Odd\n@constraint\nfn Even(n: Int): Bool { n % 2 == 0 }\n\
             fn count(doses: List<Int & Even or Odd>): Result<Int, Odd> { Ok(doses.length()) }"
        )),
        Vec::<String>::new()
    );
}
