//! Chains: a named signature whose last parameter is a `Next<End>`,
//! calling `next` to run the rest, passing it on, and running a list as a
//! chain that ends with an `End`.

use super::{assert_error, errors};

/// A shop whose orders go through a chain of `Step`s, ending with a
/// `Finish`, and `extra` added inside it.
fn shop(extra: &str) -> String {
    format!(
        "context Shop {{\n\
         error Refused\n\
         value Order {{\n item: String\n total: Int = 0\n}}\n\
         signature Finish(order: Order): Result<Int, Refused>\n\
         signature Step(order: Order, next: Next<Finish>): Result<Int, Refused>\n\
         fn priced(order: Order, next: Next<Finish>): Result<Int, Refused> = next(order with {{ total: 12 }})\n\
         fn total(order: Order): Result<Int, Refused> = Ok(order.total)\n\
         {extra}\n}}"
    )
}

#[test]
fn runs_a_list_as_a_chain_and_calls_next() {
    let source = shop(
        "fn doubled(order: Order, next: Next<Finish>): Result<Int, Refused> = {\n\
         let total = next(order)?\n\
         Ok(total * 2)\n\
         }\n\
         fn refused(order: Order, next: Next<Finish>): Result<Int, Refused> = Err(Refused)\n\
         const STEPS: List<Step> where Length(0, 4) = [doubled, priced, (order, next) -> next(order)]\n\
         fn checkout(order: Order): Result<Int, Refused> = STEPS.run(order, total)\n\
         fn quickly(order: Order): Result<Int, Refused> = STEPS.run(order, order -> Ok(1))",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn passes_next_on_to_a_function_with_the_same_end() {
    let source = shop(
        "fn on(order: Order, next: Next<Finish>): Result<Int, Refused> = priced(order, next)\n\
         value Shelf {\n step: Step\n}\n\
         fn shelved(shelf: Shelf, order: Order, next: Next<Finish>): Result<Int, Refused> = next(order)\n\
         fn through(order: Order, next: Next<Finish>): Result<Int, Refused> = shelved(Shelf { step: priced }, order, next)",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn a_next_is_only_called_or_passed_on() {
    assert_error(
        &shop("fn kept(order: Order, next: Next<Finish>): Result<Int, Refused> = {\n let later = next\n Ok(1)\n}"),
        "`next` runs the rest of the chain, so it can only be called, as in `next(...)`, or passed on as the last argument to a function that takes a `Next`",
    );
}

#[test]
fn a_next_is_only_a_last_parameter() {
    assert_error(
        &shop("value Holder {\n next: Next<Finish>\n}"),
        "`Next` can only be the last parameter of a function or a named signature, where it runs the rest of a chain",
    );

    assert_error(
        &shop("fn early(next: Next<Finish>, order: Order): Int = 1"),
        "`Next` can only be the last parameter of a function or a named signature, where it runs the rest of a chain",
    );
}

#[test]
fn a_next_names_its_end() {
    assert_error(
        &shop("fn bare(order: Order, next: Next): Result<Int, Refused> = Ok(1)"),
        "`Next` names the named signature that ends its chain, as `Next<Handler>`",
    );

    assert_error(
        &shop("fn odd(order: Order, next: Next<Step>): Result<Int, Refused> = Ok(1)"),
        "`Step` takes a `Next` of its own, so it runs as a chain and can't end one",
    );
}

#[test]
fn a_chain_takes_what_its_end_takes() {
    assert_error(
        &shop("signature Counted(count: Int, next: Next<Finish>): Result<Int, Refused>"),
        "`Counted` runs as a chain that ends with `Finish`, so before its `Next` it takes what a `Finish` takes, and it gives back what a `Finish` does",
    );
}

#[test]
fn a_next_passed_on_has_the_same_end() {
    assert_error(
        &shop(
            "signature Tally(count: Int): Result<Int, Refused>\n\
             fn counted(count: Int, next: Next<Tally>): Result<Int, Refused> = next(count)\n\
             fn mixed(order: Order, next: Next<Finish>): Result<Int, Refused> = counted(3, next)",
        ),
        "`counted` runs the rest of a chain that ends with `Tally`, and the `next` here is for one that ends with `Finish`",
    );
}

#[test]
fn a_chain_lists_no_ports_yet() {
    assert_error(
        &shop("signature Loud(order: Order, next: Next<Finish>): Result<Int, Refused> {\n calls { Console }\n}"),
        "`Loud` runs as a chain, so it can't list ports yet: take out `calls`",
    );
}

#[test]
fn a_function_that_runs_its_own_chain_is_still_caught() {
    let found = errors(&shop(
        "const STEPS: List<Step> where Length(0, 4) = [again]\n\
         fn again(order: Order, next: Next<Finish>): Result<Int, Refused> = STEPS.run(order, total)",
    ));

    assert_eq!(found.len(), 1);
    assert!(
        found[0].starts_with("function `again` may call itself"),
        "{found:?}"
    );
}
