//! A constraint checks a value of the type its first parameter has, so it
//! can only be used on a value of that type, wherever it is attached.

use super::{assert_error, errors};

/// A clinic with constraints on a `String` and on an `Int`, with `extra`
/// added inside it.
fn clinic(extra: &str) -> String {
    format!(
        "context Clinic {{\n\
         constraint Short(text: String) = text.length() < 10\n\
         constraint Overdose(mg: Int, max: Int) = mg <= max\n\
         identity PatientId for Patient: Int\n\
         aggregate Patient {{ id: PatientId }}\n\
         {extra}\n}}"
    )
}

/// The error for `Short` used on a value of type `found`, with its article.
fn short_on(found: &str) -> String {
    format!("`Short` checks a `String` and can't be used on {found}")
}

#[test]
fn a_constraint_on_a_parameter_of_another_type_is_an_error() {
    let source = clinic("fn show(count: Int where Short): Int = count");

    assert_error(&source, &short_on("an `Int`"));
}

#[test]
fn a_constraint_in_a_contract_of_another_type_is_an_error() {
    let source = clinic("fn show(count: Int): Int {\n count where Short\n} = count");

    assert_error(&source, &short_on("an `Int`"));
}

#[test]
fn only_the_first_parameter_of_a_constraint_is_the_value_it_checks() {
    let source = clinic("fn give(name: String where Overdose(4000)): String = name");

    assert_error(
        &source,
        "`Overdose` checks an `Int` and can't be used on a `String`",
    );
}

#[test]
fn a_constraint_on_a_field_result_or_identity_of_another_type_is_an_error() {
    let source = clinic("value Dose { mg: Int where Short }");
    assert_error(&source, &short_on("an `Int`"));

    let source = clinic("fn count(): Int where Short = 3");
    assert_error(&source, &short_on("an `Int`"));

    let source = clinic("identity BedId for Bed: Int where Short\naggregate Bed { id: BedId }");
    assert_error(&source, &short_on("an `Int`"));
}

#[test]
fn a_constraint_on_a_let_of_another_type_is_an_error() {
    let source =
        clinic("service Count { fn run(): Int = {\n let count: Int where Short = 3\n count\n} }");

    assert_error(&source, &short_on("an `Int`"));
}

#[test]
fn a_constraint_on_a_loop_counter_is_checked_like_any_other() {
    let source = clinic(
        "service Count { fn run(): Unit = {\n loop (let row where Range(0, 9), Short) {\n break\n }\n} }",
    );

    assert_error(&source, &short_on("an `Int`"));

    let source = clinic(
        "service Count { fn run(): Unit = {\n loop (let row where Range(0, 9), Nowhere) {\n break\n }\n} }",
    );

    assert_error(&source, "cannot find a constraint named `Nowhere`");
}

#[test]
fn each_checks_the_items_of_a_list() {
    let source = clinic("fn count(names: List<Int> where each Short): Int = names.length()");
    assert_error(&source, &short_on("an `Int`"));

    let source = clinic("fn count(names: List<String> where each Short): Int = names.length()");
    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn an_invariant_checks_the_value_or_aggregate_it_is_declared_in() {
    let source = clinic("value Dose {\n mg: Int\n invariant Short\n}");
    assert_error(&source, &short_on("a `Dose`"));

    let source = clinic(
        "constraint Ordered(dose: Dose) = dose.low <= dose.high\n\
         value Dose {\n low: Int\n high: Int\n}\n\
         identity BedId for Bed: Int\n\
         aggregate Bed {\n id: BedId\n invariant Ordered or Unmade\n error Unmade\n}",
    );

    assert_error(
        &source,
        "`Ordered` checks a `Dose` and can't be used on a `Bed`",
    );
}

#[test]
fn a_constraint_on_an_entity_does_not_check_its_identity() {
    let source = clinic(
        "identity WardId for Ward: Int\n\
         identity BedId for Bed: Int\n\
         aggregate Ward {\n id: WardId\n entity Bed {\n id: BedId\n made: Bool\n }\n}\n\
         constraint Made(bed: Ward.Bed) = bed.made\n\
         fn show(bed: BedId where Made): Int = 1",
    );

    assert_error(
        &source,
        "`Made` checks a `Ward.Bed` and can't be used on a `BedId`",
    );
}

#[test]
fn a_constraint_on_an_identitys_own_type_is_accepted() {
    let source = clinic(
        "constraint Even(number: Int) = number % 2 == 0\n\
         fn show(patient: PatientId where Even, mg: Int where Even): Int = mg",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn a_constraint_that_takes_several_types_takes_any_of_them() {
    let source = clinic(
        "constraint Fits(items: String or List<T>) = items.length() < 10\n\
         fn show(names: List<Int> where Fits, name: String where Fits): Int = 1",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn a_built_in_constraint_checks_its_own_kinds_of_value() {
    let source = clinic("fn show(name: String where Range(1, 3)): Int = 1");

    assert_error(
        &source,
        "`Range` checks an `Int`, `Float` or `Decimal` and can't be used on a `String`",
    );

    let source = clinic("fn show(count: Int where Length(0, 3)): Int = count");

    assert_error(
        &source,
        "`Length` checks a `String`, `Bytes`, `List`, `Set` or `Map` and can't be used on an `Int`",
    );

    let source = clinic(
        "fn show(patient: PatientId where Range(1, 9), names: List<String> where Length(0, 3)): Int = 1",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}
