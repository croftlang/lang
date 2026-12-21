//! Declaration checks: types, constraints and invariants.

use super::{assert_error, dungeon, errors};

#[test]
fn accepts_the_small_dungeon() {
    assert_eq!(errors(&dungeon("")), Vec::<String>::new());
}

#[test]
fn reports_unknown_and_wrong_kinds_of_type() {
    assert_error(
        &dungeon("value Door { at: Place }"),
        "can't find a type named `Place`",
    );

    let source = dungeon("const MAX: Int = 3\nvalue Door { at: MAX }");
    assert_error(&source, "expected a type, but `MAX` is a constant");
}

#[test]
fn checks_type_arguments_of_built_in_types() {
    assert_error(
        &dungeon("value Door { keys: List }"),
        "`List` takes 1 type argument, found 0",
    );

    assert_error(
        &dungeon("value Door { at: Position<Int> }"),
        "`Position` takes no type arguments",
    );
}

#[test]
fn checks_constraint_arguments_and_each() {
    let source = dungeon("value Door { width: Int where Range(1) }");
    assert_error(&source, "`Range` takes 2 arguments here, found 1");

    let source = dungeon(
        "constraint Wide(width: Int, low: Int) = width > low\nvalue Door { width: Int where Wide }",
    );

    assert_error(&source, "`Wide` takes 1 argument here, found 0");

    assert_error(
        &dungeon("value Door { width: Int where each Range(1, 2) }"),
        "`each` can only be used on a list",
    );
}

/// Making a value can't fail, so its invariant has no error: it must hold.
#[test]
fn checks_a_values_invariant_has_no_error() {
    let value = |invariant: &str| {
        dungeon(&format!(
            "constraint Ordered(span: Span) = span.low <= span.high\n\
             error Unordered\n\
             value Span {{\n low: Int\n high: Int\n {invariant}\n}}"
        ))
    };

    assert_eq!(errors(&value("invariant Ordered")), Vec::<String>::new());

    assert_error(
        &value("invariant Ordered or Unordered"),
        "making a value can't fail, so its invariant must hold: `invariant Ordered`, without `or`",
    );
}
