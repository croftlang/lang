//! `debug` and `debug_stop`: built-ins any body can call to see a value
//! while the program runs. Each gives back the value it's given.

use super::{assert_error, errors};

/// A ward whose doses must not be an overdose, with `extra` added inside it.
fn ward(extra: &str) -> String {
    format!(
        "module ward\n\
         error Lost {{}}\n\
         @constraint\nfn Overdose(mg: Int, max: Int): Bool {{ mg <= max }}\n\
         fn give(mg: Int & Overdose(4000)): Int {{ mg }}\n\
         {extra}\n"
    )
}

#[test]
fn gives_back_the_value_it_is_given() {
    let source = ward(
        "fn doubled(mg: Int): Int { debug(mg * 2) + 1 }\n\
         fn named(): String { debug(\"Ward\") }\n\
         fn listed(): List<Int> { debug_stop([1, 2]) }",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn the_value_given_back_has_the_type_of_the_value_given() {
    assert_error(
        &ward("fn named(): String { debug(5) }"),
        "expected `String`, found `Int`",
    );
}

#[test]
fn takes_one_value() {
    assert_error(
        &ward("fn doubled(mg: Int): Int { debug(mg, 2) }"),
        "`debug` takes 1 argument, found 2",
    );
}

/// A `Result` written on a line of its own must be handled, but not one
/// that's only being looked at.
#[test]
fn a_result_on_its_own_line_may_be_looked_at() {
    let source = ward(
        "fn found(): Result<Int, Lost> { Ok(1) }\n\
         fn treat(): Result<Int, Lost> {\n debug(found())\n Ok(2)\n}",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

/// Working out a value while compiling sees through `debug`, so a broken
/// constraint is still reported.
#[test]
fn a_known_value_is_still_checked() {
    assert_error(
        &ward("fn treat(): Int { give(debug(5000)) }"),
        "`give` is given `5000` for `mg`, which breaks `Overdose(4000)`",
    );
}

/// A function of the program's own named `debug` is the one that's called.
#[test]
fn a_function_of_the_same_name_comes_first() {
    let source = ward("fn debug(mg: Int): String { \"dose\" }\n fn named(): String { debug(5) }");

    assert_eq!(errors(&source), Vec::<String>::new());
}
