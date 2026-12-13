//! Closures: lambdas given as values that read names from around them,
//! which they copy when they're made.

use super::{assert_error, errors};

/// A shipping context with `Fare` and `Greeting`, and `extra` added inside
/// it.
fn shipping(extra: &str) -> String {
    format!(
        "context Shipping {{\n\
         signature Fare(miles: Int where Range(0, 500)): Int\n\
         signature Greeting(name: String): String\n\
         value Route {{\n name: String\n fare: Fare\n}}\n\
         {extra}\n}}"
    )
}

#[test]
fn a_lambda_given_as_a_value_copies_what_it_reads() {
    let source = shipping(
        "fn per_mile(rate: Int, base: Int): Fare = miles -> base + miles * rate\n\
         fn greeter(greeting: String): Greeting = name -> greeting + \", \" + name\n\
         fn route(name: String, base: Int): Route = Route { name: name, fare: miles -> miles + base }\n\
         fn nested(base: Int): Fare = {\n\
         let fares: List<Fare> where Length(0, 1) = [miles -> base]\n\
         miles -> base + 1\n\
         }",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn a_closure_calls_a_function_value_it_copied() {
    let source = shipping(
        "signature Doubled(miles: Int where Range(0, 500)): Int\n\
         fn twice(fare: Fare): Doubled = miles -> fare(miles) * 2",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn a_closure_cant_hold_its_own_named_signature() {
    assert_error(
        &shipping("fn twice(fare: Fare): Fare = miles -> fare(miles) * 2"),
        "this lambda reads `fare`, which holds a `Fare`, so a `Fare` would have to hold itself",
    );
}

#[test]
fn a_closure_cant_copy_a_name_a_set_changes() {
    assert_error(
        &shipping(
            "service Desk {\n\
             fn run() = {\n\
             let count = 1\n\
             set count = 2\n\
             let fare: Fare = miles -> miles + count\n\
             }\n\
             }",
        ),
        "this lambda reads `count`, which a `set` changes, so the copy it keeps could be out of date: give it a `let` of the value it needs",
    );
}

#[test]
fn a_closure_cant_copy_a_next() {
    assert_error(
        &shipping(
            "signature Finish(miles: Int where Range(0, 500)): Int\n\
             fn kept(miles: Int where Range(0, 500), next: Next<Finish>): Int = {\n\
             let later: Fare = m -> next(m)\n\
             1\n\
             }",
        ),
        "this lambda reads `next`, a `Next`, which is only valid while its chain runs, so it can't be a `Fare`: a lambda given as a value can only copy values",
    );
}
