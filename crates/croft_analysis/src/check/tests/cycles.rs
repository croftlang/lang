//! Constants and constraints that go round in a circle: each needs the
//! next to be worked out, and the last needs the first.

use super::{assert_error, dungeon, errors};

#[test]
fn reports_a_constant_that_uses_itself() {
    assert_error(
        &dungeon("const MAX: Int = MAX + 1"),
        "constant `MAX` uses itself, so it has no value; write it without `MAX`",
    );
}

#[test]
fn reports_constants_that_use_each_other_once() {
    assert_error(
        &dungeon("const WIDE: Int = TALL + 1\nconst TALL: Int = WIDE + 1"),
        "constant `WIDE` goes round in a circle: `WIDE` uses `TALL`, which uses `WIDE`, \
         so it has no value; write one of them without the one it uses",
    );

    assert_error(
        &dungeon("const A: Int = B\nconst B: Int = C * 2\nconst C: Int = A - 1"),
        "constant `A` goes round in a circle: `A` uses `B`, which uses `C`, which uses `A`, \
         so it has no value; write one of them without the one it uses",
    );
}

#[test]
fn reports_only_the_circle_and_not_what_uses_it() {
    assert_error(
        &dungeon("const LOW: Int = WIDE\nconst WIDE: Int = TALL + 1\nconst TALL: Int = WIDE"),
        "constant `WIDE` goes round in a circle: `WIDE` uses `TALL`, which uses `WIDE`, \
         so it has no value; write one of them without the one it uses",
    );
}

#[test]
fn finds_a_constant_used_anywhere_in_a_value() {
    assert_error(
        &dungeon("const NAMES: List<Int> = [1, 2 + NAMES.length()]"),
        "constant `NAMES` uses itself, so it has no value; write it without `NAMES`",
    );
}

#[test]
fn accepts_constants_that_share_what_they_use() {
    let source = dungeon("const A: Int = B + C\nconst B: Int = C * 2\nconst C: Int = 3");

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn reports_a_constraint_that_uses_itself() {
    assert_error(
        &dungeon("@constraint\nfn Big(x: Int): Bool { x > 1 && Big(x - 1) }"),
        "constraint function `Big` uses itself, so checking it never ends; write it without `Big`",
    );
}

#[test]
fn reports_constraints_that_use_each_other() {
    let source = dungeon(
        "@constraint\nfn Big(x: Int): Bool { x > 1 && Small(x) }\n\
         @constraint\nfn Small(x: Int): Bool { Big(x) }\n\
         fn f(x: Int & Big): Int { x }",
    );

    assert_error(
        &source,
        "constraint function `Big` goes round in a circle: `Big` uses `Small`, which uses `Big`, \
         so checking it never ends; write one of them without the one it uses",
    );
}

#[test]
fn reports_a_constant_and_a_constraint_that_use_each_other() {
    let source = dungeon(
        "const READY: Bool = Positive(3)\n\
         @constraint\nfn Positive(x: Int): Bool { READY && x > 0 }",
    );

    assert_error(
        &source,
        "constant `READY` goes round in a circle: `READY` uses `Positive`, which uses `READY`, \
         so it has no value; write one of them without the one it uses",
    );
}

#[test]
fn reports_a_function_that_calls_itself_and_not_the_constraint_calling_it() {
    let source = dungeon(
        "fn halves(x: Int): Int { if x < 2 { 0 } 1 + halves(x / 2) }\n\
         @constraint\nfn Even(x: Int): Bool { halves(x) >= 0 && Small(x) }\n\
         @constraint\nfn Small(x: Int): Bool { x < 100 }",
    );

    assert_error(
        &source,
        "function `halves` calls itself, so the stack it needs has no known size, \
         and every program's stack needs one; use a loop instead",
    );
}
