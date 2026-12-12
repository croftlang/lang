//! Signatures with a name of their own: what fits one, where a value of one
//! can be held and called, and calls through one that come back round.

use super::{assert_error, errors};

/// A shipping context with two fares that fit `Fare`, and `extra` added
/// inside it.
fn shipping(extra: &str) -> String {
    format!(
        "context Shipping {{\n\
         signature Fare(miles: Int where Range(0, 500)): Int\n\
         value Route {{\n name: String\n fare: Fare\n}}\n\
         fn flat(miles: Int where Range(0, 500)): Int = 12\n\
         fn by_mile(miles: Int where Range(0, 500)): Int = miles * 2\n\
         {extra}\n}}"
    )
}

#[test]
fn holds_functions_and_lambdas_as_values_and_calls_them() {
    let source = shipping(
        "const ROUTES: List<Route> where Length(0, 2) = [\n\
         Route { name: \"Oban to Mull\", fare: flat },\n\
         Route { name: \"Uig to Tarbert\", fare: miles -> miles + 30 },\n\
         ]\n\
         fn cost(route: Route, miles: Int where Range(0, 500)): Int = route.fare(miles)\n\
         fn apply(fare: Fare, miles: Int where Range(0, 500)): Int = fare(miles)\n\
         fn both(): Int = apply(flat, 4) + apply(miles -> 1, 4)\n\
         fn first(): Option<Fare> = Some(by_mile)",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn a_function_that_takes_other_parameters_doesnt_fit() {
    let source = shipping(
        "fn wide(miles: Int): Int = miles\n\
         fn pick(): Fare = wide",
    );

    assert_error(
        &source,
        "`wide` doesn't fit `Fare`: its parameter `miles` is `Int`, and a `Fare`'s `miles` is \
         `Int where Range(0, 500)`",
    );
}

#[test]
fn a_function_that_gives_back_another_type_doesnt_fit() {
    let source = shipping(
        "fn named(miles: Int where Range(0, 500)): String = \"far\"\n\
         fn pick(): Fare = named",
    );

    assert_error(
        &source,
        "`named` doesn't fit `Fare`: it gives back `String`, and a `Fare` gives back `Int`",
    );
}

#[test]
fn a_function_named_where_no_signature_is_expected_isnt_a_value() {
    let source = shipping("fn pick(): Int = {\n let fare = flat\n 1\n}");

    assert_error(
        &source,
        "`flat` is a function, so it's called, as in `flat(...)`. To hold it as a value, give it \
         where a named signature's type is written, such as a parameter or a `let` of that type",
    );
}

#[test]
fn a_lambda_given_as_a_value_reads_only_its_own_parameters() {
    let source = shipping("fn pick(base: Int): Fare = miles -> miles + base");

    assert_error(
        &source,
        "this lambda reads `base`, so it can't be a `Fare`: a lambda given as a value can only \
         read its own parameters. Pass `base` as a parameter, or use a named function",
    );
}

#[test]
fn an_aggregate_cant_hold_a_function() {
    let source = shipping(
        "identity VoyageId for Voyage: Int\n\
         aggregate Voyage {\n id: VoyageId\n route: Route\n}",
    );

    assert_error(
        &source,
        "field `route` holds a `Fare` in `Route.fare`, so it can't be in aggregate `Voyage`: \
         only values, enum variants, parameters, `let`s, lists and constants can hold a function",
    );
}

#[test]
fn a_function_cant_be_compared_or_be_a_maps_key() {
    let compared = shipping("fn same(a: Fare, b: Fare): Bool = a == b");

    assert_error(
        &compared,
        "can't compare values of `Fare`: a function can't be compared",
    );

    let keyed = shipping(
        "import { Map } from Std.Collections\n\
         fn count(fares: Map<Fare, Int>): Int = 1",
    );

    assert_error(
        &keyed,
        "a map's key can't be `Fare`, which is a named signature: a map's keys are compared, and a \
         function can't be",
    );
}

#[test]
fn a_signature_has_no_contract_lines() {
    let source = shipping("signature Checked(miles: Int): Int {\n miles > 0\n}");

    assert_error(
        &source,
        "a named signature has no contract lines: write `miles > 0` on each function that fits \
         `Checked` instead",
    );
}

#[test]
fn a_call_through_a_parameter_that_comes_back_round_is_an_error() {
    let source = shipping(
        "fn apply(fare: Fare, miles: Int where Range(0, 500)): Int = fare(miles)\n\
         fn back(miles: Int where Range(0, 500)): Int = apply(back, miles)",
    );

    assert_error(
        &source,
        "function `back` may call itself, through a function it passes on that calls what it's \
         given, so the stack it needs has no known size, and every program's stack needs one; \
         use a loop instead",
    );
}

#[test]
fn a_call_through_a_parameter_reaches_only_what_its_callers_give() {
    // `via` fits `Fare` and calls `apply`, but only `flat` is ever given
    // to `apply`, so there's no circle.
    let source = shipping(
        "fn apply(fare: Fare, miles: Int where Range(0, 500)): Int = fare(miles)\n\
         fn via(miles: Int where Range(0, 500)): Int = apply(flat, miles)\n\
         fn held(): Fare = via",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn a_call_through_a_list_reaches_what_the_list_is_given() {
    let source = shipping(
        "fn chosen(fares: List<Fare>): Int = match fares.first() {\n\
         Some(fare) -> fare(1)\n\
         None -> 0\n\
         }\n\
         fn loops(miles: Int where Range(0, 500)): Int = chosen([loops])",
    );

    assert_error(
        &source,
        "function `loops` may call itself, through a function it passes on that calls what it's \
         given, so the stack it needs has no known size, and every program's stack needs one; \
         use a loop instead",
    );
}

#[test]
fn a_call_through_a_field_reaches_only_what_that_field_is_given() {
    // Raptor's shape: the kernel runs each middleware in a config's list,
    // the router is one of them, and the router runs each route's own
    // middleware with the same function. No route has the router in its
    // list, so there's no circle.
    let source = shipping(
        "signature Step(miles: Int): Int\n\
         value Config {\n steps: List<Step> where Length(0, 4)\n}\n\
         value Leg {\n steps: List<Step> where Length(0, 4) = []\n}\n\
         const LEGS: List<Leg> where Length(0, 2) = [Leg { steps: [] }]\n\
         fn run(steps: List<Step> where Length(0, 4), miles: Int): Int =\n\
         steps.fold(miles, (total, step) -> step(total))\n\
         fn routed(miles: Int): Int = match LEGS.first() {\n\
         Some(leg) -> run(leg.steps, miles)\n\
         None -> miles\n\
         }\n\
         fn kernel(miles: Int): Int = run(Config { steps: [routed] }.steps, miles)",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn a_call_through_a_value_from_anywhere_reaches_every_function_given_as_it() {
    let source = shipping(
        "fn pick(fares: List<Fare>, at: Int): Fare = fares.get(at).unwrap_or(flat)\n\
         fn chosen(fare: Fare): Int = fare(1)\n\
         fn far(miles: Int where Range(0, 500)): Int = chosen(pick([flat], miles))\n\
         fn listed(): List<Fare> = [far]",
    );

    assert_eq!(errors(&source).len(), 1);
}

/// A context with a `Log` port, a signature that lists it and `extra`.
fn office(extra: &str) -> String {
    format!(
        "context Office {{\n\
         port Log {{\n fn write(entry: String): Unit\n}}\n\
         signature Note(entry: String): Unit {{\n calls {{ Log }}\n}}\n\
         signature Plain(entry: String): Unit\n\
         {extra}\n}}"
    )
}

#[test]
fn only_a_service_calls_through_a_signature_that_lists_ports() {
    let source = office("fn send(note: Note): Unit = note(\"a\")");

    assert_error(
        &source,
        "a `Note` calls ports, so only a service operation or the domain can call one",
    );
}

#[test]
fn an_operation_fits_only_a_signature_that_lists_ports() {
    let source = office(
        "service Desk {\n\
         calls { Log }\n\
         fn write(entry: String) = Log.write(entry)\n\
         fn quiet(entry: String) = Unit\n\
         fn pick() = {\n\
         let note: Note = write\n\
         let plain: Plain = quiet\n\
         note(\"a\")\n\
         }\n\
         }",
    );

    assert_error(
        &source,
        "`quiet` doesn't fit `Plain`: it's a service operation, so it only fits a named signature \
         that lists ports, which only services call through: add `calls { ... }` to `Plain`, or make \
         `quiet` a function",
    );
}

#[test]
fn a_task_cant_call_through_a_signature_that_lists_ports_yet() {
    let source = office(
        "service Desk {\n\
         export { open }\n\
         calls { Log }\n\
         fn write(entry: String) = Log.write(entry)\n\
         fn open() = spawn note()\n\
         fn note() = {\n\
         let note: Note = write\n\
         note(\"a\")\n\
         }\n\
         }",
    );

    assert_error(
        &source,
        "a `Note` calls ports, and a call through one can't pause inside a task yet, as this one \
         would in the task `Desk.note`: call a named operation here, or take the ports out of \
         `Note`",
    );
}
