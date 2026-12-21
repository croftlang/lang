//! An enum keeps which variant it is in one byte, so it has at most 256.

use super::{assert_error, dungeon, errors};

/// An enum called `name` with `count` variants without fields, named
/// `prefix` and a number, after `first` (a line of its own, or empty).
fn numbered(name: &str, first: &str, prefix: &str, count: usize) -> String {
    let variants: String = (0..count).map(|n| format!("  {prefix}{n}\n")).collect();

    format!("enum {name} {{\n{first}{variants}}}")
}

#[test]
fn accepts_an_enum_with_256_variants() {
    let source = dungeon(&numbered("Tile", "", "T", 256));

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn reports_a_plain_enum_with_more_than_256_variants() {
    let source = dungeon(&numbered("Tile", "", "T", 257));

    assert_error(
        &source,
        "enum `Tile` has 257 variants, but an enum can't have more than 256; \
         split it into smaller enums",
    );
}

#[test]
fn reports_an_enum_whose_variants_carry_fields() {
    let source = dungeon(&numbered("Tile", "  Coins(count: Int)\n", "T", 300));

    assert_error(
        &source,
        "enum `Tile` has 301 variants, but an enum can't have more than 256; \
         split it into smaller enums",
    );
}

#[test]
fn counts_the_variants_an_enum_includes() {
    let low = numbered("Low", "", "L", 200);
    let tile = numbered("Tile", "  ..Low\n", "T", 57);
    let source = dungeon(&format!("{low}\n{tile}"));

    assert_error(
        &source,
        "enum `Tile` has 257 variants with the ones it includes, but an enum can't have \
         more than 256; split it into smaller enums",
    );
}

#[test]
fn accepts_an_enum_of_errors_with_more_than_256_variants() {
    let problem = numbered("Problem", "  ..Locked\n", "P", 300);
    let source = dungeon(&format!(
        "error Locked\n{}",
        problem.replacen("enum", "error", 1)
    ));

    assert_eq!(errors(&source), Vec::<String>::new());
}
