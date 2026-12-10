//! The domain and its context map.

use super::check_files;

/// A context that exports a service that fails.
const SHOP: &str = "context Shop {\n export { Open }\n error Closed\n service Open {\n export { run }\n fn run(): Result<Unit, Closed> = Err(Closed) }\n}";
/// A context with an aggregate and nothing exported.
const STOCK: &str =
    "context Stock {\n identity ItemId for Item: Int\n aggregate Item { id: ItemId }\n}";

/// A `Market` domain listing `contexts`, that runs `body`.
fn domain(contexts: &str, body: &str) -> String {
    format!("domain Market {{\n contexts {{ {contexts} }}\n import {{ Open }} from Shop\n}} = {{\n{body}\n}}")
}

#[test]
fn accepts_a_domain_that_lists_every_context() {
    let market = domain("Shop, Stock", "Open.run()?");
    assert!(check_files(&[SHOP, STOCK, &market]).is_ok());
}

#[test]
fn reports_a_context_left_out_of_the_domain() {
    let errors = check_files(&[SHOP, STOCK, &domain("Shop", "Open.run()?")])
        .err()
        .unwrap();

    assert_eq!(
        errors,
        vec!["context `Stock` is not in the `contexts` of domain `Market`"]
    );
}

#[test]
fn reports_an_unknown_context() {
    let errors = check_files(&[SHOP, STOCK, &domain("Shop, Stock, Till", "Open.run()?")])
        .err()
        .unwrap();

    assert_eq!(errors, vec!["cannot find a context named `Till`"]);
}

/// A context that uses `Shop`.
const TILL: &str = "context Till {\n import { Open } from Shop\n}";

#[test]
fn lets_a_context_import_only_from_contexts_upstream_of_it() {
    assert!(check_files(&[
        SHOP,
        STOCK,
        TILL,
        &domain("Till uses Shop, Stock", "Open.run()?")
    ])
    .is_ok());

    let errors = check_files(&[
        SHOP,
        STOCK,
        TILL,
        &domain("Shop, Stock, Till", "Open.run()?"),
    ])
    .err()
    .unwrap();

    assert_eq!(
        errors,
        vec!["`Till` can't use `Shop` until `contexts` says so: add `Till uses Shop`"]
    );
}

#[test]
fn reports_uses_lines_that_go_round_in_a_circle() {
    let errors = check_files(&[
        SHOP,
        STOCK,
        TILL,
        &domain(
            "Till uses Shop, Stock uses Till, Shop uses Stock",
            "Open.run()?",
        ),
    ])
    .err()
    .unwrap();

    assert_eq!(
        errors,
        vec!["the `uses` lines in `contexts` go round in a circle through `Shop`"]
    );
}

#[test]
fn keeps_the_direction_of_uses() {
    let errors = check_files(&[
        SHOP,
        STOCK,
        TILL,
        &domain("Shop uses Till, Stock", "Open.run()?"),
    ])
    .err()
    .unwrap();

    assert_eq!(
        errors,
        vec!["`Till` can't use `Shop` until `contexts` says so: add `Till uses Shop`"]
    );
}

#[test]
fn reports_a_context_that_uses_itself() {
    let errors = check_files(&[
        SHOP,
        STOCK,
        TILL,
        &domain("Till uses Shop, Stock uses Stock", "Open.run()?"),
    ])
    .err()
    .unwrap();

    assert_eq!(
        errors,
        vec![
            "the `uses` lines in `contexts` go round in a circle through `Stock`",
            "context `Stock` can't use itself",
        ]
    );
}

#[test]
fn reports_a_second_domain() {
    let second = "domain Bazaar {\n contexts { Shop, Stock }\n} = Unit";

    let errors = check_files(&[SHOP, STOCK, &domain("Shop, Stock", "Open.run()?"), second])
        .err()
        .unwrap();

    assert_eq!(
        errors,
        vec!["a program has one domain, and `Market` is already declared"]
    );
}

#[test]
fn lets_the_domain_pass_up_any_error_but_not_reach_inside_contexts() {
    assert!(check_files(&[
        SHOP,
        STOCK,
        &domain("Shop, Stock", "Open.run()?\n Open.run()?")
    ])
    .is_ok());

    let market =
        "domain Market {\n contexts { Shop, Stock }\n import { Closed } from Shop\n} = Unit";
    let errors = check_files(&[SHOP, STOCK, market]).err().unwrap();
    assert_eq!(errors, vec!["context `Shop` does not export `Closed`"]);
}

/// A context whose functions give back an `Int`, fail with an error, or fail
/// with an enum that includes an aggregate's errors when that aggregate has none.
const CLINIC: &str = "context Clinic {
 export { give, admit, Shift }
 identity BedId for Bed: Int
 aggregate Bed { id: BedId }
 error Overdosed
 enum WardError { include Bed.Error }
 enum Shift { Day, Night }
 fn give(mg: Int): Result<Int, Overdosed> = mg
 fn admit(mg: Int): Result<Int, WardError> = mg
}";

/// The errors from a `Hospital` domain over `Clinic` that runs `body`.
fn clinic_errors(body: &str) -> Vec<String> {
    let hospital = format!(
        "domain Hospital {{\n contexts {{ Clinic }}\n import {{ give, admit, Shift }} from Clinic\n}} = {body}"
    );

    let errors = check_files(&[CLINIC, &hospital]).err().unwrap_or_default();

    for message in &errors {
        assert!(!message.contains("``"), "blank type in `{message}`");
        assert!(!message.contains(", >"), "blank type in `{message}`");
    }

    errors
}

#[test]
fn reports_a_domain_body_that_does_not_end_with_unit() {
    let expected = vec!["the domain body must end with `Unit`, found `Int`"];
    assert_eq!(clinic_errors("give(5)?"), expected);
    assert_eq!(clinic_errors("{\n let dose = give(5)?\n dose\n}"), expected);
    assert_eq!(clinic_errors("{\n {\n 5\n }\n}"), expected);

    assert_eq!(
        clinic_errors("give(5)"),
        vec!["the domain body must end with `Unit`, found `Result<Int, Overdosed>`"]
    );

    assert_eq!(
        clinic_errors("match Shift.Day {\n Day -> 1\n Night -> Unit\n}"),
        expected
    );
}

#[test]
fn reports_ok_and_err_with_the_wrong_value_in_the_domain_body() {
    assert_eq!(
        clinic_errors("Ok(5)"),
        vec![
            "the domain body must end with `Unit`, found `Int`",
            "expected `Unit`, found `Int`",
        ]
    );

    assert_eq!(
        clinic_errors("Err(5)"),
        vec![
            "the domain body must end with `Unit`, found `Result<Unit, Int>`",
            "expected an error, found `Int`",
        ]
    );

    assert_eq!(clinic_errors("Ok(Unit)"), Vec::<String>::new());
}

#[test]
fn reports_a_guard_in_the_domain_body_that_gives_back_a_value() {
    assert_eq!(
        clinic_errors("{\n if 1 > 0 {\n 3\n }\n Unit\n}"),
        vec!["this guard gives back `Int`, but the domain body must end with `Unit`"]
    );
}

#[test]
fn reports_a_result_the_domain_body_could_pass_up_that_does_not_fail_with_an_error() {
    let clinic =
        "context Clinic {\n export { count }\n fn count(mg: Int): Result<Int, Int> = mg\n}";
    let hospital = "domain Hospital {\n contexts { Clinic }\n import { count } from Clinic\n} = {\n let total = count(5)?\n Unit\n}";

    assert_eq!(
        check_files(&[clinic, hospital]).err().unwrap_or_default(),
        vec!["`Int` isn't an error, so it can't be the error side of a `Result`"]
    );
}

#[test]
fn lets_the_domain_body_pass_up_an_enum_of_errors_that_has_none_yet() {
    assert_eq!(
        clinic_errors("{\n let bed = admit(5)?\n Unit\n}"),
        Vec::<String>::new()
    );
}

/// A context with a generic function, value and translation, all exported.
const GENERIC_CLINIC: &str = "context Clinic {\n export { same, Pair, Pairs }\n fn double(n: Int): Int = n * 2\n fn same<T>(item: T): T = item\n value Pair<A, B> { first: A  second: B }\n translation Pairs<T>(item: T): Pair<T, Int> = Pair { first: item, second: double(1) }\n}";

/// The errors checking `GENERIC_CLINIC` reports with a domain that runs `body`.
fn generic_clinic_errors(body: &str) -> Vec<String> {
    let hospital = format!("domain Hospital {{\n contexts {{ Clinic }}\n import {{ same, Pair, Pairs }} from Clinic\n}} = {{\n{body}\n}}");

    check_files(&[GENERIC_CLINIC, &hospital])
        .err()
        .unwrap_or_default()
}

#[test]
fn lets_the_domain_body_call_a_generic_function() {
    assert_eq!(
        generic_clinic_errors("let four = same(4)\n let both = same(same(\"two\"))\n Unit"),
        Vec::<String>::new()
    );
}

#[test]
fn lets_the_domain_body_make_and_name_a_generic_value() {
    let body = "let pair: Pair<Pair<Int, Bool>, String> = Pair { first: Pair { first: 1, second: true }, second: \"a\" }\n let made = Pair { first: 1, second: \"b\" }\n Unit";

    assert_eq!(generic_clinic_errors(body), Vec::<String>::new());
}

#[test]
fn lets_the_domain_body_call_a_generic_translation() {
    assert_eq!(
        generic_clinic_errors("let pair = Pairs(true)\n let second: Int = pair.second\n Unit"),
        Vec::<String>::new()
    );
}

#[test]
fn reports_an_unknown_type_argument_in_the_domain_body() {
    assert_eq!(
        generic_clinic_errors("let pair: Pair<Nope, Int> = Pair { first: 1, second: 2 }\n Unit"),
        vec!["cannot find a type named `Nope`"]
    );
}
