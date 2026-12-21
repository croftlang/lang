//! Starting values: what a field holds when a record or error leaves it out,
//! and what a module's `let mut` starts as.

use super::{assert_error, dungeon, errors};

#[test]
fn leaves_out_a_field_with_a_starting_value() {
    let source = dungeon(
        "struct Speed { x: Int, y: Int = 0 }\n\
         fn walk(): Speed { Speed { x: 1 } }\n\
         fn climb(): Speed { Speed { x: 0, y: 1 } }",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn still_needs_the_fields_without_one() {
    let source = dungeon(
        "struct Speed { x: Int, y: Int = 0 }\n\
         fn stand(): Speed { Speed { y: 1 } }",
    );

    assert_error(&source, "`Speed` needs a value for `x`");
}

#[test]
fn checks_a_starting_value_against_its_type() {
    let source = dungeon("struct Speed { x: Int = \"fast\" }");
    assert_error(&source, "expected `Int`, found `String`");
}

#[test]
fn reports_a_starting_value_that_breaks_its_constraints() {
    let source = dungeon("struct Lives { count: Int & Range(0, 9) = 12 }");

    assert_error(
        &source,
        "`Lives` starts with `12` for `count`, which breaks `Range(0, 9)`",
    );
}

#[test]
fn reads_constants_but_not_other_fields() {
    let source = dungeon(
        "const MAX_LIVES: Int = 3\n\
         struct Lives { count: Int = MAX_LIVES }",
    );

    assert_eq!(errors(&source), Vec::<String>::new());

    let source = dungeon("struct Lives { most: Int, count: Int = most }");
    assert_error(&source, "can't find `most` here");
}

#[test]
fn gives_a_value_with_an_id_starting_values() {
    let source = dungeon(
        "struct Room {\n\
             id: RoomId\n\
             lives: Int & Range(0, 9) = 3\n\
             visited: Bool = false\n\
         }\n\
         fn open(id: RoomId): Room { Room { id } }",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn gives_errors_starting_values() {
    let source = dungeon(
        "error Blocked { reason: String & Length(0, 32) = \"a wall\" }\n\
         fn blocked(): Result<Unit, Blocked> { Err(Blocked {}) }",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn gives_generic_values_starting_values() {
    let source = dungeon(
        "struct Shelf<T> { items: List<T> & Length(0, 4) = [], name: String & Length(0, 32) }\n\
         fn empty(): Shelf<Int> { Shelf { name: \"top\" } }",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn explains_that_variant_fields_have_no_starting_values() {
    let source = dungeon("enum Item { Coins(count: Int = 1), Flask }");

    assert_error(
        &source,
        "a variant's fields have no starting values, since they are given like arguments",
    );
}

#[test]
fn reports_a_modules_let_mut_that_starts_breaking_its_constraints() {
    let source = dungeon(
        "@export\n@port\n fn tick(): Unit \n\
         module fixed_clock\n\nlet mut \
             ticks: Int & Range(0, 9) = 10\n\
             \n@adapter(dungeon.tick)\nfn tick(): Unit { Unit }\n\
         ",
    );

    assert_error(
        &source,
        "`ticks` starts as `10`, which breaks `Range(0, 9)`",
    );
}

#[test]
fn reports_a_modules_let_mut_list_that_starts_longer_than_its_length() {
    let source = dungeon(
        "@export\n@port\n fn tick(): Unit \n\
         module fixed_clock\n\nlet mut \
             ticks: List<Int> & Length(0, 1) = [1, 2]\n\
             \n@adapter(dungeon.tick)\nfn tick(): Unit { Unit }\n\
         ",
    );

    assert_error(
        &source,
        "`ticks` starts as `[1, 2]`, which breaks `Length(0, 1)`",
    );
}
