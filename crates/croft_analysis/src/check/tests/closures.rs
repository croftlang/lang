//! Closures: lambdas given as values that read names from around them,
//! which they copy when they're made.

use super::{assert_error, errors};

/// A shipping context with `Fare` and `Greeting`, and `extra` added inside
/// it.
fn shipping(extra: &str) -> String {
    format!(
        "module shipping\n\
         @signature\nfn Fare(miles: Int & Range(0, 500)): Int\n\
         @signature\nfn Greeting(name: String): String\n\
         struct Route {{\n name: String & Length(0, 32)\n fare: Fare\n}}\n\
         {extra}\n"
    )
}

#[test]
fn a_lambda_given_as_a_value_copies_what_it_reads() {
    let source = shipping(
        "fn per_mile(rate: Int, base: Int): Fare { miles -> base + miles * rate }\n\
         fn greeter(greeting: String): Greeting { name -> greeting + \", \" + name }\n\
         fn route(name: String, base: Int): Route { Route { name: name, fare: miles -> miles + base } }\n\
         fn nested(base: Int): Fare {\n\
         let fares: List<Fare> & Length(0, 1) = [miles -> base]\n\
         miles -> base + 1\n\
         }",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn a_closure_calls_a_function_value_it_copied() {
    let source = shipping(
        "@signature\nfn Doubled(miles: Int & Range(0, 500)): Int\n\
         fn twice(fare: Fare): Doubled { miles -> fare(miles) * 2 }",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn a_closure_cant_hold_its_own_named_signature() {
    assert_error(
        &shipping("fn twice(fare: Fare): Fare { miles -> fare(miles) * 2 }"),
        "this lambda reads `fare`, which holds a `Fare`, so a `Fare` would have to hold itself",
    );
}

#[test]
fn a_closure_cant_copy_a_let_mut_that_changes() {
    assert_error(
        &shipping(
            "@io\n\
             fn run() {\n\
             let mut count = 1\n\
             count = 2\n\
             let fare: Fare = miles -> miles + count\n\
             }",
        ),
        "this lambda reads `count`, a `let mut` that changes, so the copy it keeps could be out of date: give it a `let` of the value it needs",
    );
}

#[test]
fn a_closure_cant_copy_a_next() {
    assert_error(
        &shipping(
            "@signature\nfn Finish(miles: Int & Range(0, 500)): Int\n\
             fn kept(miles: Int & Range(0, 500), next: Next<Finish>): Int {\n\
             let later: Fare = m -> next(m)\n\
             1\n\
             }",
        ),
        "this lambda reads `next`, a `Next`, which is only valid while its chain runs, so it can't be a `Fare`: a lambda given as a value can only copy values",
    );
}
