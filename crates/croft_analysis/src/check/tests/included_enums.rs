//! A value of an included enum where the enum that includes it is expected.
//! Each enum numbers its variants its own way, so the value is translated
//! where it becomes the other. A whole list, set, map, option or result of
//! one would need every item translated, so it isn't taken for one of the
//! other, as a list of `Int` isn't taken for a list of `Decimal`.

use super::errors;

/// A context with `Low`, `Tile` that includes it and `High` that doesn't,
/// and `extra` in it.
fn tiles(extra: &str) -> String {
    format!(
        "module tiles\n\
         enum Low {{ A, B }}\n\
         enum High {{ C, D }}\n\
         enum Tile {{\n\
           ..Low,\n\
           X\n\
         }}\n\
         {extra}\n"
    )
}

/// `==` compares an included enum with the enum that includes it either way
/// round, in the type that includes the other.
#[test]
fn compares_an_included_enum_either_way_round() {
    let source = tiles(
        "fn same(tile: Tile, low: Low): Bool { tile == low }\n\
         fn also(tile: Tile, low: Low): Bool { low == tile }\n\
         fn differ(tile: Tile, low: Low): Bool { low != tile }",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

/// Two enums where neither includes the other still can't be compared.
#[test]
fn enums_that_dont_include_each_other_cant_be_compared() {
    let source = tiles("fn same(low: Low, high: High): Bool { low == high }");

    assert_eq!(
        errors(&source),
        vec!["expected `Low`, found `High`".to_string()]
    );
}

/// A single value is taken, and so is each item of a list literal and the
/// value in `Some` and `Ok`, since each is translated as it's made.
#[test]
fn takes_an_included_value_on_its_own() {
    let source = tiles(
        "struct Missing {}\n\
         fn one(low: Low): Tile { low }\n\
         fn items(low: Low): List<Tile> { [Tile.X, low] }\n\
         fn maybe(low: Low): Option<Tile> { Some(low) }\n\
         fn found(low: Low): Result<Tile, Missing> { Ok(low) }",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

/// A whole list, set, map, option or result of the included enum isn't taken
/// for one of the enum that includes it.
#[test]
fn doesnt_take_a_whole_collection_of_an_included_enum() {
    let source = tiles(
        "import { Map, Set } from std.collections\n\
         struct Missing {}\n\
         fn items(lows: List<Low>): List<Tile> { lows }\n\
         fn kinds(lows: Set<Low>): Set<Tile> { lows }\n\
         fn named(lows: Map<String, Low>): Map<String, Tile> { lows }\n\
         fn maybe(low: Option<Low>): Option<Tile> { low }\n\
         fn found(low: Result<Low, Missing>): Result<Tile, Missing> { low }",
    );

    assert_eq!(
        errors(&source),
        vec![
            "expected `List<Tile>`, found `List<Low>`".to_string(),
            "expected `Set<Tile>`, found `Set<Low>`".to_string(),
            "expected `Map<String, Tile>`, found `Map<String, Low>`".to_string(),
            "expected `Option<Tile>`, found `Option<Low>`".to_string(),
            "expected `Result<Tile, Missing>`, found `Result<Low, Missing>`".to_string(),
        ]
    );
}

/// Errors all share one C type, so a list of an error enum is still taken
/// for a list of an error enum that includes it.
#[test]
fn takes_a_whole_list_of_an_included_error_enum() {
    let source = "module doors\n\
         struct Locked {}\n\
         enum Inner {\n\
           ..Locked,\n\
           Closed\n\
         }\n\
         enum Outer {\n\
           ..Inner,\n\
           Broken\n\
         }\n\
         fn all(inner: List<Inner>): List<Outer> { inner }\n\
         ";

    assert_eq!(errors(source), Vec::<String>::new());
}
