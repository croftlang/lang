//! Declaration checks: types, constraints and invariants.

use super::{assert_error, dungeon, errors};

#[test]
fn accepts_the_small_dungeon() {
    assert_eq!(errors(&dungeon("")), Vec::<String>::new());
}

#[test]
fn reports_unknown_and_wrong_kinds_of_type() {
    assert_error(
        &dungeon("struct Door { at: Place }"),
        "can't find a type named `Place`",
    );

    let source = dungeon("const MAX: Int = 3\nstruct Door { at: MAX }");
    assert_error(&source, "expected a type, but `MAX` is a constant");
}

#[test]
fn checks_type_arguments_of_built_in_types() {
    assert_error(
        &dungeon("struct Door { keys: List & Length(0, 16) }"),
        "`List` takes 1 type argument, found 0",
    );

    assert_error(
        &dungeon("struct Door { at: Position<Int> }"),
        "`Position` takes no type arguments",
    );
}

#[test]
fn checks_constraint_arguments() {
    let source = dungeon("struct Door { width: Int & Range(1) }");
    assert_error(&source, "`Range` takes 2 arguments here, found 1");

    let source = dungeon(
        "@constraint\nfn Wide(width: Int, low: Int): Bool { width > low }\nstruct Door { width: Int & Wide }",
    );

    assert_error(&source, "`Wide` takes 1 argument here, found 0");
}

/// Making a struct can't fail, so its invariant has no error: it must hold.
#[test]
fn checks_a_structs_invariant_has_no_error() {
    let value = |invariant: &str| {
        dungeon(&format!(
            "@constraint\nfn Ordered(span: Span): Bool {{ span.low <= span.high }}\n\
             error Unordered {{}}\n\
             struct Span {{\n low: Int\n high: Int\n {invariant}\n}}"
        ))
    };

    assert_eq!(errors(&value("invariant Ordered")), Vec::<String>::new());

    assert_error(
        &value("invariant Ordered or Unordered"),
        "making a struct can't fail, so its invariant must hold: `invariant Ordered`, without `or`",
    );
}

/// Fields in braces after a name that isn't a struct or an error say what
/// the name is.
#[test]
fn names_what_braces_after_a_constant_need() {
    assert_error(
        &dungeon("const LIMIT: Int = 1\nfn made(): Int {\n  let wrong = LIMIT { n: 1 }\n  1\n}"),
        "expected a struct or error, but `LIMIT` is a constant",
    );
}
