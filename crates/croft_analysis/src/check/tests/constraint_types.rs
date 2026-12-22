//! A constraint checks a value of the type its first parameter has, so it
//! can only be used on a value of that type, wherever it is attached.

use super::{assert_error, errors};

/// A clinic with constraints on a `String` and on an `Int`, with `extra`
/// added inside it.
fn clinic(extra: &str) -> String {
    format!(
        "module clinic\n\
         @constraint\nfn Short(text: String): Bool {{ text.length() < 10 }}\n\
         @constraint\nfn Overdose(mg: Int, max: Int): Bool {{ mg <= max }}\n\
         struct PatientId: Int\n\
         struct Patient {{ id: PatientId }}\n\
         {extra}\n"
    )
}

/// The error for `Short` used on a value of type `found`, with its article.
fn short_on(found: &str) -> String {
    format!("`Short` checks a `String` and can't be used on {found}")
}

#[test]
fn a_constraint_on_a_parameter_of_another_type_is_an_error() {
    let source = clinic("fn show(count: Int & Short): Int { count }");

    assert_error(&source, &short_on("an `Int`"));
}

#[test]
fn a_constraint_in_a_contract_of_another_type_is_an_error() {
    let source = clinic("fn show(count: Int & Short): Int { count }");

    assert_error(&source, &short_on("an `Int`"));
}

#[test]
fn only_the_first_parameter_of_a_constraint_is_the_value_it_checks() {
    let source = clinic("fn give(name: String & Overdose(4000)): String { name }");

    assert_error(
        &source,
        "`Overdose` checks an `Int` and can't be used on a `String`",
    );
}

#[test]
fn a_constraint_on_a_field_result_or_identity_of_another_type_is_an_error() {
    let source = clinic("struct Dose { mg: Int & Short }");
    assert_error(&source, &short_on("an `Int`"));

    let source = clinic("fn count(): Int & Short { 3 }");
    assert_error(&source, &short_on("an `Int`"));

    let source = clinic("struct BedId: Int & Short\nstruct Bed { id: BedId }");
    assert_error(&source, &short_on("an `Int`"));
}

#[test]
fn a_constraint_on_a_let_of_another_type_is_an_error() {
    let source = clinic("@io\nfn run(): Int {\nlet count: Int & Short = 3\ncount\n} ");

    assert_error(&source, &short_on("an `Int`"));
}

#[test]
fn a_constraint_on_a_loop_counter_is_checked_like_any_other() {
    let source =
        clinic("@io\nfn run(): Unit {\nloop (let row: Int & Range(0, 9) & Short) {\nbreak\n}\n} ");

    assert_error(&source, &short_on("an `Int`"));

    let source = clinic(
        "@io\nfn run(): Unit {\nloop (let row: Int & Range(0, 9) & Nowhere) {\nbreak\n}\n} ",
    );

    assert_error(&source, "can't find a constraint named `Nowhere`");
}

#[test]
fn each_checks_the_items_of_a_list() {
    let source = clinic("fn count(names: List<Int & Short>): Int { names.length() }");
    assert_error(&source, &short_on("an `Int`"));

    let source = clinic("fn count(names: List<String & Short>): Int { names.length() }");
    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn an_invariant_checks_the_value_it_is_declared_in() {
    let source = clinic("struct Dose {\n mg: Int\n invariant Short\n}");
    assert_error(&source, &short_on("a `Dose`"));

    let source = clinic(
        "@constraint\nfn Ordered(dose: Dose): Bool { dose.low <= dose.high }\n\
         struct Dose {\n low: Int\n high: Int\n}\n\
         struct BedId: Int\n\
         struct Bed {\n id: BedId\n invariant Ordered\n}",
    );

    assert_error(
        &source,
        "`Ordered` checks a `Dose` and can't be used on a `Bed`",
    );
}

#[test]
fn a_constraint_that_takes_several_types_takes_any_of_them() {
    let source = clinic(
        "@constraint\nfn Fits(items: String or List<T>): Bool { items.length() < 10 }\n\
         fn show(names: List<Int> & Fits, name: String & Fits): Int { 1 }",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn a_built_in_constraint_checks_its_own_kinds_of_value() {
    let source = clinic("fn show(name: String & Range(1, 3)): Int { 1 }");

    assert_error(
        &source,
        "`Range` checks an `Int`, `Float` or `Decimal` and can't be used on a `String`",
    );

    let source = clinic("fn show(count: Int & Length(0, 3)): Int { count }");

    assert_error(
        &source,
        "`Length` checks a `String`, `Bytes`, `List`, `Set` or `Map` and can't be used on an `Int`",
    );

    let source = clinic(
        "fn show(patient: Int & Range(1, 9), names: List<String> & Length(0, 3)): Int { 1 }",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}
