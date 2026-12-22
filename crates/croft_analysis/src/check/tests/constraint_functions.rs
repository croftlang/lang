//! Constraint functions: `@constraint fn AtLeast(value: Int, low: Int): Bool`,
//! used in types after `&` and called in bodies as plain pure functions.

use super::{assert_error, errors};

/// A module with `AtLeast` and `extra` beside it.
fn numbers(extra: &str) -> String {
    format!(
        "module numbers\n\
         @constraint\nfn AtLeast(value: Int, low: Int): Bool {{ value >= low }}\n\
         {extra}\n"
    )
}

#[test]
fn calls_a_constraint_function_in_a_body() {
    let source = numbers(
        "fn passed(score: Int): Bool { AtLeast(score, 10) }\n\
         fn both(score: Int): Bool { AtLeast(value: score, low: 1) && !AtLeast(score, 99) }\n\
         fn high(score: Int & AtLeast(3)): Int { if AtLeast(score, 10) { 1 } 0 }",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn checks_a_call_to_a_constraint_function_as_a_call() {
    assert_error(
        &numbers("fn passed(score: Int): Bool { AtLeast(score) }"),
        "`AtLeast` needs a value for `low`",
    );

    assert_error(
        &numbers("fn passed(score: Int): Int { AtLeast(score, 10) }"),
        "expected `Int`, found `Bool`",
    );

    assert_error(
        &numbers("fn passed(score: String): Bool { AtLeast(score, 10) }"),
        "expected `Int`, found `String`",
    );
}

#[test]
fn names_a_constraint_function_in_pascal_case() {
    assert_error(
        "module numbers\n@constraint\nfn at_least(value: Int, low: Int): Bool { value >= low }\n",
        "constraint function `at_least` should be written in PascalCase, since it's used in types beside `Range` and `Length`",
    );

    assert_error(
        "module numbers\nfn AtLeast(value: Int, low: Int): Bool { value >= low }\n",
        "function `AtLeast` should be written in snake_case",
    );
}

#[test]
fn keeps_a_constraint_function_pure() {
    assert_error(
        "module game\n@port\nfn print(text: String)\n\
         @constraint\nfn Loud(n: Int): Bool {\n print(\"x\")\n n > 0\n}\n",
        "`print` is a port, and a constraint function can't call one: the compiler runs a constraint to check the values it already knows, so its body must be pure",
    );

    assert_error(
        "module game\n@port\nfn print(text: String)\n\
         @io\nfn loud(n: Int): Bool {\n print(\"x\")\n n > 0\n}\n\
         @constraint\nfn Loud(n: Int): Bool { loud(n) }\n\
         fn fine(n: Int): Bool { Loud(n) }\n",
        "constraint function `Loud` calls `loud`, which is `@io`, but a constraint can't be `@io`: the compiler runs it to check the values it already knows, so its body must be pure",
    );

    assert_error(
        "module game\nlet mut count: Int & Range(0, 9) = 0\n\
         @constraint\nfn Counted(n: Int): Bool { n < count }\n",
        "constraint function `Counted` reads `count`, a module's `let mut`, but a constraint can't be `@io`: the compiler runs it to check the values it already knows, so its body must be pure",
    );
}
