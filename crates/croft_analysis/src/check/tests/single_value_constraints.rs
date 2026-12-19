//! A constraint added where a single-value type is used, `tile: Tile where
//! OwnTile`, is worked out by `croft check` when the value is known, as one
//! on an `Int` is: made with `Tile(65)`, or read from a constant.

use super::{assert_error, errors};

/// A context with a single-value type `Tile`, the constraint `OwnTile` on
/// it, and `extra` added inside it.
fn tiles(extra: &str) -> String {
    format!(
        "context Shapes {{\n\
         value Tile: Int where Range(32, 191)\n\
         constraint OwnTile(tile: Tile) = tile.value >= 128\n\
         const A: Tile = 65\n\
         const BRICK: Tile = 128\n\
         fn take(tile: Tile where OwnTile): Int = tile.value\n\
         {extra}\n}}"
    )
}

#[test]
fn a_single_value_made_from_a_number_is_checked_at_a_parameter() {
    let source = tiles("fn run(): Int = take(Tile(65))");

    assert_error(
        &source,
        "`take` is given `65` for `tile`, which breaks `OwnTile`",
    );
}

#[test]
fn a_single_value_constant_is_checked_at_a_parameter() {
    let source = tiles("fn run(): Int = take(A)");

    assert_error(
        &source,
        "`take` is given `65` for `tile`, which breaks `OwnTile`",
    );
}

#[test]
fn a_single_value_that_keeps_the_constraint_is_accepted() {
    let source = tiles("fn run(): Int = take(BRICK) + take(Tile(BRICK.value + 1))");

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn a_single_value_is_checked_at_a_field() {
    let source = tiles(
        "value Cell {\n tile: Tile where OwnTile\n}\n\
         fn cell(): Cell = Cell { tile: Tile(65) }",
    );

    assert_error(
        &source,
        "`Cell` is given `65` for `tile`, which breaks `OwnTile`",
    );
}

#[test]
fn a_single_value_is_checked_at_a_let() {
    let source = tiles("fn run(): Int = {\n let tile: Tile where OwnTile = A\n tile.value\n}");

    assert_eq!(
        errors(&source),
        vec!["`tile` starts as `65`, which breaks `OwnTile`".to_string()]
    );
}

#[test]
fn a_single_value_is_checked_at_a_result() {
    let source = tiles(
        "fn own(number: Int): Tile where OwnTile = Tile(number)\n\
         fn run(): Int = own(65).value",
    );

    assert_error(&source, "`own(65)` gives back `65`, which breaks `OwnTile`");
}

#[test]
fn a_single_value_is_checked_at_a_port_operation() {
    let source = "context Shapes {\n\
                  value Tile: Int where Range(32, 191)\n\
                  constraint OwnTile(tile: Tile) = tile.value >= 128\n\
                  const A: Tile = 65\n\
                  port Screen {\n fn load_tile(tile: Tile where OwnTile)\n}\n\
                  service Show {\n fn run() {\n calls { Screen }\n} = {\n\
                  Screen.load_tile(A)\n}\n}\n}";

    assert_error(
        source,
        "`Screen.load_tile` is given `65` for `tile`, which breaks `OwnTile`",
    );
}

#[test]
fn a_single_value_compared_with_another_is_worked_out() {
    let source = tiles(
        "constraint NotBrick(tile: Tile) = tile != BRICK\n\
         fn place(tile: Tile where NotBrick): Int = tile.value\n\
         fn run(): Int = place(Tile(128)) + place(A)",
    );

    assert_eq!(
        errors(&source),
        vec!["`place` is given `128` for `tile`, which breaks `NotBrick`".to_string()]
    );
}
